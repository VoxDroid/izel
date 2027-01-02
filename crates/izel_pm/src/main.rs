#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use std::env;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
enum NewProjectKind {
    Bin,
    Lib,
    Workspace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    New {
        name: String,
        kind: NewProjectKind,
    },
    Init {
        kind: NewProjectKind,
    },
    Build {
        release: bool,
        target: Option<String>,
        locked: bool,
        frozen: bool,
        incremental: bool,
    },
    Run {
        args: Vec<String>,
    },
    Test {
        filter: Option<String>,
        threads: Option<usize>,
    },
    Bench {
        filter: Option<String>,
        iters: Option<usize>,
        warmup: Option<usize>,
        json: bool,
    },
    Check {
        locked: bool,
        frozen: bool,
    },
    Lock {
        check: bool,
    },
    Verify,
    Fmt {
        check: bool,
    },
    Lint,
    Doc {
        open: bool,
    },
    Add {
        package: String,
        version: Option<String>,
        dev: bool,
    },
    Remove {
        package: String,
    },
    Update,
    Publish,
    Clean,
    Tree,
    Audit,
    Repl {
        eval: Option<String>,
    },
    Version,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectLayout {
    Cargo,
    Izel,
    Unknown,
}

fn usage() -> &'static str {
    "izel new <name> [--lib | --bin | --workspace]\n\
izel init [--lib | --bin | --workspace]\n\
izel build [--release] [--target <triple>] [--locked | --frozen] [--incremental]\n\
izel run [-- <args>]\n\
izel test [filter] [--threads <n>]\n\
izel bench [filter] [--iters <n>] [--warmup <n>] [--json]\n\
izel check [--locked | --frozen]\n\
izel lock [--check]\n\
izel verify\n\
izel fmt [--check]\n\
izel lint\n\
izel doc [--open]\n\
izel add <pkg>[@<version>] [--dev]\n\
izel remove <pkg>\n\
izel update\n\
izel publish\n\
izel clean\n\
izel tree\n\
izel audit\n\
izel repl [--eval <expr>]\n\
izel version | --version | -V"
}

fn parse_command(args: &[String]) -> Result<Command, String> {
    if args.is_empty() {
        return Ok(Command::Help);
    }

    match args[0].as_str() {
        "new" => parse_new_command(args),
        "init" => parse_init_command(args),
        "build" => parse_build_command(args),
        "run" => {
            if args.len() == 1 {
                Ok(Command::Run { args: Vec::new() })
            } else if args[1] == "--" {
                Ok(Command::Run {
                    args: args[2..].to_vec(),
                })
            } else {
                Err("usage: izel run [-- <args>]".to_string())
            }
        }
        "test" => parse_test_command(args),
        "bench" => parse_bench_command(args),
        "check" => {
            if args.len() == 1 {
                return Ok(Command::Check {
                    locked: false,
                    frozen: false,
                });
            }
            if args.len() == 2 && args[1] == "--locked" {
                return Ok(Command::Check {
                    locked: true,
                    frozen: false,
                });
            }
            if args.len() == 2 && args[1] == "--frozen" {
                return Ok(Command::Check {
                    locked: true,
                    frozen: true,
                });
            }
            Err("usage: izel check [--locked | --frozen]".to_string())
        }
        "lock" => {
            if args.len() == 1 {
                return Ok(Command::Lock { check: false });
            }
            if args.len() == 2 && args[1] == "--check" {
                return Ok(Command::Lock { check: true });
            }
            Err("usage: izel lock [--check]".to_string())
        }
        "verify" => {
            if args.len() != 1 {
                return Err("usage: izel verify".to_string());
            }
            Ok(Command::Verify)
        }
        "fmt" => {
            if args.len() == 1 {
                return Ok(Command::Fmt { check: false });
            }
            if args.len() == 2 && args[1] == "--check" {
                return Ok(Command::Fmt { check: true });
            }
            Err("usage: izel fmt [--check]".to_string())
        }
        "lint" => {
            if args.len() != 1 {
                return Err("usage: izel lint".to_string());
            }
            Ok(Command::Lint)
        }
        "doc" => {
            if args.len() == 1 {
                return Ok(Command::Doc { open: false });
            }
            if args.len() == 2 && args[1] == "--open" {
                return Ok(Command::Doc { open: true });
            }
            Err("usage: izel doc [--open]".to_string())
        }
        "add" => parse_add_command(args),
        "remove" => {
            if args.len() != 2 {
                return Err("usage: izel remove <pkg>".to_string());
            }
            Ok(Command::Remove {
                package: args[1].clone(),
            })
        }
        "update" => {
            if args.len() != 1 {
                return Err("usage: izel update".to_string());
            }
            Ok(Command::Update)
        }
        "publish" => {
            if args.len() != 1 {
                return Err("usage: izel publish".to_string());
            }
            Ok(Command::Publish)
        }
        "clean" => {
            if args.len() != 1 {
                return Err("usage: izel clean".to_string());
            }
            Ok(Command::Clean)
        }
        "tree" => {
            if args.len() != 1 {
                return Err("usage: izel tree".to_string());
            }
            Ok(Command::Tree)
        }
        "audit" => {
            if args.len() != 1 {
                return Err("usage: izel audit".to_string());
            }
            Ok(Command::Audit)
        }
        "repl" => parse_repl_command(args),
        "--version" | "-V" | "version" => Ok(Command::Version),
        "--help" | "-h" | "help" => Ok(Command::Help),
        other => Err(format!("unknown command: {}", other)),
    }
}

fn parse_repl_command(args: &[String]) -> Result<Command, String> {
    if args.len() == 1 {
        return Ok(Command::Repl { eval: None });
    }
    if args.len() == 3 && (args[1] == "--eval" || args[1] == "-e") {
        if args[2].trim().is_empty() {
            return Err("usage: izel repl [--eval <expr>]".to_string());
        }
        return Ok(Command::Repl {
            eval: Some(args[2].clone()),
        });
    }
    Err("usage: izel repl [--eval <expr>]".to_string())
}

#[derive(Debug, Default, Clone)]
struct ReplSession {
    imports: Vec<String>,
    defs: Vec<String>,
    stmts: Vec<String>,
}

impl ReplSession {
    fn render_source(&self, extra_stmt: Option<&str>) -> String {
        let mut out = String::new();
        let has_io = self.imports.iter().any(|i| i.trim() == "draw std/io");
        if !has_io {
            out.push_str("draw std/io\n");
        }
        for imp in &self.imports {
            out.push_str(imp);
            out.push('\n');
        }
        for def in &self.defs {
            out.push_str(def);
            out.push('\n');
        }
        out.push_str("forge main() -> int {\n");
        for st in &self.stmts {
            out.push_str("    ");
            out.push_str(st);
            out.push('\n');
        }
        if let Some(stmt) = extra_stmt {
            out.push_str("    ");
            out.push_str(stmt);
            out.push('\n');
        }
        out.push_str("    give 0;\n}\n");
        out
    }

    fn clear(&mut self) {
        self.imports.clear();
        self.defs.clear();
        self.stmts.clear();
    }
}

fn extract_jit_stdout(raw: &str) -> String {
    let marker = "----------------------\n";
    if let Some(pos) = raw.rfind(marker) {
        raw[pos + marker.len()..].to_string()
    } else {
        raw.to_string()
    }
}

fn format_repl_stmt(line: &str) -> (bool, String) {
    let trimmed = line.trim();
    if trimmed.starts_with("let ") {
        let stmt = if trimmed.ends_with(';') {
            trimmed.to_string()
        } else {
            format!("{};", trimmed)
        };
        (true, stmt)
    } else if trimmed.starts_with("print(")
        || trimmed.starts_with("println(")
        || trimmed.starts_with("println_int(")
        || trimmed.starts_with("println_f64(")
        || trimmed.starts_with("eprintln(")
        || trimmed.ends_with(';')
    {
        let stmt = if trimmed.ends_with(';') {
            trimmed.to_string()
        } else {
            format!("{};", trimmed)
        };
        (false, stmt)
    } else if trimmed.starts_with('"') && trimmed.ends_with('"') {
        (false, format!("println({});", trimmed))
    } else {
        (false, format!("println_int({});", trimmed))
    }
}

fn map_io<T>(res: std::io::Result<T>, context: &str) -> Result<T, String> {
    match res {
        Ok(v) => Ok(v),
        Err(e) => Err(format!("{}: {}", context, e)),
    }
}

thread_local! {
    static FORCE_PM_CWD_FAIL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FORCE_PM_REPL_WRITE_FAIL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn current_dir_checked() -> io::Result<PathBuf> {
    if FORCE_PM_CWD_FAIL.with(|c| c.replace(false)) {
        return Err(io::Error::other("injected cwd error"));
    }
    env::current_dir()
}

fn current_dir_or_err() -> Result<PathBuf, String> {
    map_io(current_dir_checked(), "failed to read current directory")
}

struct ReplTempGuard(PathBuf);

impl Drop for ReplTempGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn create_repl_temp_file_in(
    dir: &Path,
    pid: u32,
    nanos: u128,
    next_seq: &mut dyn FnMut() -> u64,
    max_attempts: usize,
) -> Result<(PathBuf, fs::File), String> {
    for _ in 0..max_attempts {
        let seq = next_seq();
        let candidate = dir.join(format!("izel_repl_{}_{}_{}.iz", pid, nanos, seq));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => return Ok((candidate, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return map_io(Err(e), "failed to write repl temp file"),
        }
    }
    map_io(
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "exhausted repl temp file candidates",
        )),
        "failed to write repl temp file",
    )
}

fn write_repl_temp_file_in(
    dir: &Path,
    pid: u32,
    nanos: u128,
    next_seq: &mut dyn FnMut() -> u64,
    max_attempts: usize,
    source: &str,
) -> Result<ReplTempGuard, String> {
    let (tmp, mut file) = create_repl_temp_file_in(dir, pid, nanos, next_seq, max_attempts)?;
    let guard = ReplTempGuard(tmp);
    let write_res = if FORCE_PM_REPL_WRITE_FAIL.with(|c| c.replace(false)) {
        Err(io::Error::other("injected repl write error"))
    } else {
        use std::io::Write as _;
        file.write_all(source.as_bytes())
    };
    map_io(write_res, "failed to write repl temp file")?;
    Ok(guard)
}

fn run_izelc_candidates_output(
    candidates: &[String],
    tmp: &Path,
) -> Result<std::process::Output, String> {
    for candidate in candidates {
        match ProcessCommand::new(candidate)
            .arg("--run")
            .arg(tmp)
            .output()
        {
            Ok(output) => return Ok(output),
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("failed to run {}: {}", candidate, e)),
        }
    }
    Err("failed to run izelc: executable not found".to_string())
}

fn eval_izel_source_with_izelc(source: &str) -> Result<String, String> {
    let candidates = discover_izelc_candidates();
    static REPL_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let guard = write_repl_temp_file_in(
        &env::temp_dir(),
        std::process::id(),
        nanos,
        &mut || REPL_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        64,
        source,
    )?;
    let tmp = &guard.0;
    let output = run_izelc_candidates_output(&candidates, tmp)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else {
            stdout.trim().to_string()
        };
        return Err(msg);
    }
    Ok(extract_jit_stdout(&String::from_utf8_lossy(&output.stdout)))
}

fn run_repl_loop(
    reader: &mut dyn io::BufRead,
    writer: &mut dyn io::Write,
    eval_fn: &mut dyn FnMut(&str) -> Result<String, String>,
) -> Result<(), String> {
    let mut session = ReplSession::default();
    let _ = writeln!(
        writer,
        "Izel v{} REPL — type :help for commands, :quit to exit",
        env!("CARGO_PKG_VERSION")
    );
    let mut lines = io::BufRead::lines(reader);
    loop {
        let _ = write!(writer, "izel> ");
        let _ = writer.flush();
        let Some(next) = lines.next() else {
            break;
        };
        let line = map_io(next, "failed to read repl input")?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == ":quit" || trimmed == ":exit" {
            break;
        }
        if trimmed == ":help" {
            let _ = writeln!(
                writer,
                "Commands: :help, :vars, :clear, :load <file>, :quit"
            );
            continue;
        }
        if trimmed == ":clear" {
            session.clear();
            let _ = writeln!(writer, "Session cleared.");
            continue;
        }
        if trimmed == ":vars" {
            let _ = writeln!(
                writer,
                "imports: {}, defs: {}, stmts: {}",
                session.imports.len(),
                session.defs.len(),
                session.stmts.len()
            );
            for s in &session.stmts {
                let _ = writeln!(writer, "  {}", s);
            }
            continue;
        }
        if let Some(path_arg) = trimmed.strip_prefix(":load ") {
            let path = path_arg.trim();
            match fs::read_to_string(path) {
                Ok(content) => {
                    session.defs.push(content);
                    let _ = writeln!(writer, "Loaded {}", path);
                }
                Err(e) => {
                    let _ = writeln!(writer, "error: failed to load {}: {}", path, e);
                }
            }
            continue;
        }
        if trimmed.starts_with("draw ") {
            session.imports.push(trimmed.to_string());
            let src = session.render_source(None);
            if let Err(e) = eval_fn(&src) {
                session.imports.pop();
                let _ = writeln!(writer, "error: {}", e);
            }
            continue;
        }
        if matches!(
            trimmed.split_whitespace().next(),
            Some(
                "forge"
                    | "struct"
                    | "enum"
                    | "shape"
                    | "scroll"
                    | "weave"
                    | "dual"
                    | "alias"
                    | "ward"
            )
        ) {
            session.defs.push(trimmed.to_string());
            let src = session.render_source(None);
            if let Err(e) = eval_fn(&src) {
                session.defs.pop();
                let _ = writeln!(writer, "error: {}", e);
            }
            continue;
        }
        let (persist, stmt) = format_repl_stmt(trimmed);
        let src = session.render_source(Some(&stmt));
        match eval_fn(&src) {
            Ok(out) => {
                if !out.is_empty() {
                    let _ = write!(writer, "{}", out);
                }
                if persist {
                    session.stmts.push(stmt);
                }
            }
            Err(e) => {
                let _ = writeln!(writer, "error: {}", e);
            }
        }
    }
    Ok(())
}

fn execute_repl(eval: Option<String>) -> Result<(), String> {
    if let Some(expr) = eval {
        let session = ReplSession::default();
        let (_, stmt) = format_repl_stmt(&expr);
        let src = session.render_source(Some(&stmt));
        let out = eval_izel_source_with_izelc(&src)?;
        if !out.is_empty() {
            print!("{}", out);
        }
        return Ok(());
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut stdin_lock = stdin.lock();
    let mut stdout_lock = stdout.lock();
    let mut eval = eval_izel_source_with_izelc;
    run_repl_loop(&mut stdin_lock, &mut stdout_lock, &mut eval)
}

fn parse_new_command(args: &[String]) -> Result<Command, String> {
    if args.len() < 2 {
        return Err("usage: izel new <name> [--lib | --bin | --workspace]".to_string());
    }

    let mut kind = NewProjectKind::Bin;
    let mut kind_flag_count = 0usize;

    for flag in &args[2..] {
        match flag.as_str() {
            "--lib" => {
                kind = NewProjectKind::Lib;
                kind_flag_count += 1;
            }
            "--bin" => {
                kind = NewProjectKind::Bin;
                kind_flag_count += 1;
            }
            "--workspace" => {
                kind = NewProjectKind::Workspace;
                kind_flag_count += 1;
            }
            _ => {
                return Err("usage: izel new <name> [--lib | --bin | --workspace]".to_string());
            }
        }
    }

    if kind_flag_count > 1 {
        return Err("choose only one of --lib, --bin, or --workspace".to_string());
    }

    Ok(Command::New {
        name: args[1].clone(),
        kind,
    })
}

fn parse_init_command(args: &[String]) -> Result<Command, String> {
    let mut kind = NewProjectKind::Bin;
    let mut kind_flag_count = 0usize;

    for flag in &args[1..] {
        match flag.as_str() {
            "--lib" => {
                kind = NewProjectKind::Lib;
                kind_flag_count += 1;
            }
            "--bin" => {
                kind = NewProjectKind::Bin;
                kind_flag_count += 1;
            }
            "--workspace" => {
                kind = NewProjectKind::Workspace;
                kind_flag_count += 1;
            }
            _ => {
                return Err("usage: izel init [--lib | --bin | --workspace]".to_string());
            }
        }
    }

    if kind_flag_count > 1 {
        return Err("choose only one of --lib, --bin, or --workspace".to_string());
    }

    Ok(Command::Init { kind })
}

fn parse_build_command(args: &[String]) -> Result<Command, String> {
    let mut release = false;
    let mut target = None;
    let mut locked = false;
    let mut frozen = false;
    let mut incremental = false;

    let mut idx = 1usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--release" => {
                release = true;
                idx += 1;
            }
            "--locked" => {
                locked = true;
                idx += 1;
            }
            "--frozen" => {
                locked = true;
                frozen = true;
                idx += 1;
            }
            "--incremental" => {
                incremental = true;
                idx += 1;
            }
            "--target" => {
                if idx + 1 >= args.len() {
                    return Err(
                        "usage: izel build [--release] [--target <triple>] [--locked | --frozen] [--incremental]"
                            .to_string(),
                    );
                }
                target = Some(args[idx + 1].clone());
                idx += 2;
            }
            _ => {
                return Err(
                    "usage: izel build [--release] [--target <triple>] [--locked | --frozen] [--incremental]"
                        .to_string(),
                );
            }
        }
    }

    Ok(Command::Build {
        release,
        target,
        locked,
        frozen,
        incremental,
    })
}

fn parse_test_command(args: &[String]) -> Result<Command, String> {
    let mut filter = None;
    let mut threads = None;
    let mut idx = 1usize;

    if idx < args.len() && !args[idx].starts_with('-') {
        filter = Some(args[idx].clone());
        idx += 1;
    }

    while idx < args.len() {
        match args[idx].as_str() {
            "--threads" => {
                if idx + 1 >= args.len() {
                    return Err("usage: izel test [filter] [--threads <n>]".to_string());
                }
                let parsed = args[idx + 1]
                    .parse::<usize>()
                    .map_err(|_| "--threads expects a positive integer".to_string())?;
                if parsed == 0 {
                    return Err("--threads expects a positive integer".to_string());
                }
                threads = Some(parsed);
                idx += 2;
            }
            _ => {
                return Err("usage: izel test [filter] [--threads <n>]".to_string());
            }
        }
    }

    Ok(Command::Test { filter, threads })
}

fn parse_bench_command(args: &[String]) -> Result<Command, String> {
    let mut filter = None;
    let mut iters = None;
    let mut warmup = None;
    let mut json = false;
    let mut idx = 1usize;

    while idx < args.len() {
        match args[idx].as_str() {
            "--json" => {
                json = true;
                idx += 1;
            }
            "--iters" => {
                if idx + 1 >= args.len() {
                    return Err(
                        "usage: izel bench [filter] [--iters <n>] [--warmup <n>] [--json]"
                            .to_string(),
                    );
                }
                let n = args[idx + 1]
                    .parse::<usize>()
                    .map_err(|_| "--iters expects a positive integer".to_string())?;
                if n == 0 {
                    return Err("--iters expects a positive integer".to_string());
                }
                iters = Some(n);
                idx += 2;
            }
            "--warmup" => {
                if idx + 1 >= args.len() {
                    return Err(
                        "usage: izel bench [filter] [--iters <n>] [--warmup <n>] [--json]"
                            .to_string(),
                    );
                }
                let n = args[idx + 1]
                    .parse::<usize>()
                    .map_err(|_| "--warmup expects a non-negative integer".to_string())?;
                warmup = Some(n);
                idx += 2;
            }
            other if !other.starts_with('-') && filter.is_none() => {
                filter = Some(other.to_string());
                idx += 1;
            }
            _ => {
                return Err(
                    "usage: izel bench [filter] [--iters <n>] [--warmup <n>] [--json]".to_string(),
                );
            }
        }
    }

    Ok(Command::Bench {
        filter,
        iters,
        warmup,
        json,
    })
}

fn parse_add_command(args: &[String]) -> Result<Command, String> {
    if args.len() < 2 {
        return Err("usage: izel add <pkg>[@<version>] [--dev]".to_string());
    }

    let (package, version) = split_package_spec(&args[1])?;
    let mut dev = false;

    for flag in &args[2..] {
        match flag.as_str() {
            "--dev" => dev = true,
            _ => return Err("usage: izel add <pkg>[@<version>] [--dev]".to_string()),
        }
    }

    Ok(Command::Add {
        package,
        version,
        dev,
    })
}

fn split_package_spec(spec: &str) -> Result<(String, Option<String>), String> {
    if let Some((package, version)) = spec.split_once('@') {
        if package.is_empty() || version.is_empty() {
            return Err("package spec must be <pkg> or <pkg>@<version>".to_string());
        }
        Ok((package.to_string(), Some(version.to_string())))
    } else {
        if spec.is_empty() {
            return Err("package spec must be <pkg> or <pkg>@<version>".to_string());
        }
        Ok((spec.to_string(), None))
    }
}

fn init_project_in_dir(root: &Path, kind: NewProjectKind) -> io::Result<()> {
    if root.join("Izel.toml").exists() {
        return Err(io::Error::new(
            ErrorKind::AlreadyExists,
            "Izel.toml already exists in this directory",
        ));
    }
    let pkg_name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("izel_app");
    write_project_scaffold(root, pkg_name, kind)
}

fn write_project_scaffold(root: &Path, pkg_name: &str, kind: NewProjectKind) -> io::Result<()> {
    let manifest_path = root.join("Izel.toml");
    if !manifest_path.exists() {
        match kind {
            NewProjectKind::Workspace => {
                fs::write(&manifest_path, "[workspace]\nmembers = []\n")?;
            }
            NewProjectKind::Bin | NewProjectKind::Lib => {
                fs::write(
                    &manifest_path,
                    format!(
                        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\n\n[dependencies]\n",
                        pkg_name
                    ),
                )?;
            }
        }
    }

    match kind {
        NewProjectKind::Workspace => {}
        NewProjectKind::Bin => {
            let src = root.join("src");
            fs::create_dir_all(&src)?;
            let main_path = src.join("main.iz");
            if !main_path.exists() {
                fs::write(&main_path, "forge main() -> i32 {\n    give 0;\n}\n")?;
            }
        }
        NewProjectKind::Lib => {
            let src = root.join("src");
            fs::create_dir_all(&src)?;
            let lib_path = src.join("lib.iz");
            if !lib_path.exists() {
                fs::write(
                    &lib_path,
                    "open forge hello() -> str {\n    \"Hello, Izel!\"\n}\n",
                )?;
            }
        }
    }
    Ok(())
}

fn create_project(name: &str, kind: NewProjectKind) -> io::Result<()> {
    if name.trim().is_empty()
        || name.contains('"')
        || name.contains('\\')
        || name.contains('#')
        || name.chars().any(char::is_control)
        || name.contains('[')
        || name.contains(']')
        || name.contains('=')
        || Path::new(name)
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid project name or path: '{}'", name),
        ));
    }
    let root = Path::new(name);
    let pkg_name = root.file_name().and_then(|s| s.to_str()).unwrap_or(name);
    fs::create_dir_all(root)?;
    write_project_scaffold(root, pkg_name, kind)
}

fn is_dry_run() -> bool {
    matches!(
        env::var("IZEL_PM_DRY_RUN")
            .ok()
            .map(|v| v.to_ascii_lowercase())
            .as_deref(),
        Some("1") | Some("true") | Some("yes") | Some("on")
    )
}

fn run_external(program: &str, args: &[String]) -> Result<(), String> {
    if is_dry_run() {
        println!("DRY-RUN: {} {}", program, args.join(" "));
        return Ok(());
    }

    let status = ProcessCommand::new(program)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| format!("failed to run {}: {}", program, e))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} exited with status {}",
            program,
            status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".to_string())
        ))
    }
}

fn run_cargo(args: &[String]) -> Result<(), String> {
    run_external("cargo", args)
}

fn detect_project_layout() -> ProjectLayout {
    let cwd = match current_dir_checked() {
        Ok(dir) => dir,
        Err(_) => PathBuf::from("."),
    };
    if cwd.join("Cargo.toml").exists() {
        ProjectLayout::Cargo
    } else if cwd.join("Izel.toml").exists() {
        ProjectLayout::Izel
    } else {
        ProjectLayout::Unknown
    }
}

fn parse_bin_path_from_manifest(manifest_src: &str) -> Option<String> {
    let mut in_bin = false;

    for raw_line in manifest_src.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if let Some(inner) = line
            .strip_prefix("[[")
            .and_then(|s| s.split('#').next())
            .map(str::trim)
            .and_then(|s| s.strip_suffix("]]"))
        {
            in_bin = inner.trim() == "bin";
            continue;
        }

        if line.starts_with('[') && line.split('#').next().unwrap_or("").trim().ends_with(']') {
            in_bin = false;
            continue;
        }

        if in_bin {
            if let Some((lhs, rhs)) = line.split_once('=') {
                if lhs.trim() == "path" {
                    if let Ok(value) = parse_toml_string_value(rhs.trim()) {
                        if !value.is_empty() {
                            return Some(value);
                        }
                    }
                }
            }
        }
    }

    None
}

fn resolve_izel_entry_source() -> Result<PathBuf, String> {
    let cwd = current_dir_checked().unwrap_or_default();
    let manifest_path = cwd.join("Izel.toml");
    let mut candidates = Vec::new();

    let manifest_src = fs::read_to_string(&manifest_path).unwrap_or_default();
    if let Some(path) = parse_bin_path_from_manifest(&manifest_src) {
        let p = Path::new(&path);
        if p.is_absolute()
            || p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(format!(
                "unsafe [[bin]] path '{}' in Izel.toml (absolute or parent traversal disallowed)",
                path
            ));
        }
        candidates.push(cwd.join(p));
    }

    candidates.push(cwd.join("src/main.iz"));
    candidates.push(cwd.join("main.iz"));
    candidates.push(cwd.join("src/lib.iz"));

    if let Some(path) = candidates.iter().find(|p| p.exists()) {
        return Ok(path.clone());
    }

    let expected = candidates
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");

    Err(format!(
        "could not find an Izel entry source; expected one of: {}",
        expected
    ))
}

fn discover_izelc_candidates_with(
    explicit: Option<&str>,
    current_exe: Option<&Path>,
) -> Vec<String> {
    let mut out = Vec::new();

    if let Some(explicit) = explicit {
        let explicit = explicit.trim();
        if !explicit.is_empty() {
            out.push(explicit.to_string());
            return out;
        }
    }

    let izelc_bin = format!("izelc{}", env::consts::EXE_SUFFIX);
    out.push(izelc_bin.clone());

    if let Some(current_exe) = current_exe {
        let sibling = current_exe.with_file_name(&izelc_bin);
        if sibling.exists() {
            out.push(sibling.to_string_lossy().to_string());
        }
    }

    out.dedup();
    out
}

fn discover_izelc_candidates() -> Vec<String> {
    let explicit = env::var("IZEL_PM_IZELC").ok();
    let current_exe = env::current_exe().ok();
    discover_izelc_candidates_with(explicit.as_deref(), current_exe.as_deref())
}

fn collect_dep_paths_recursive(
    root: &Path,
    dir: &Path,
    visited: &mut std::collections::HashSet<PathBuf>,
    entries: &mut std::collections::BTreeMap<String, PathBuf>,
) {
    let canon = fs::canonicalize(dir).unwrap_or(dir.to_path_buf());
    if !visited.insert(canon) {
        return;
    }
    let Ok(raw) = fs::read_to_string(dir.join("Izel.toml")) else {
        return;
    };
    let Ok(manifest) = izel_pm::manifest::parse_manifest(&raw) else {
        return;
    };
    for (name, dep) in manifest.dependencies {
        match dep {
            izel_pm::Dependency::Path(raw_rel) => {
                let rel = izel_pm::manifest::extract_path_from_dep(&raw_rel).unwrap_or(raw_rel);
                let resolved = dir.join(&rel);
                entries.entry(name).or_insert(resolved.clone());
                collect_dep_paths_recursive(root, &resolved, visited, entries);
            }
            izel_pm::Dependency::Git(spec) => {
                let cache = project_cache_dir(root);
                let cached = izel_pm::lockfile::resolve_cached_git_dir(
                    cache.as_deref(),
                    &name,
                    &spec.canonical_source(),
                    &spec.ref_label(),
                )
                .unwrap_or_else(|| root.join(".izel").join("git").join(&name));
                if cached.is_dir() {
                    entries.entry(name).or_insert(cached.clone());
                    collect_dep_paths_recursive(root, &cached, visited, entries);
                }
            }
            izel_pm::Dependency::Version(_) => {}
        }
    }
}

fn collect_izel_dep_paths(cwd: &Path) -> Option<String> {
    let mut visited = std::collections::HashSet::new();
    let mut entries = std::collections::BTreeMap::new();
    collect_dep_paths_recursive(cwd, cwd, &mut visited, &mut entries);
    if entries.is_empty() {
        None
    } else {
        let pairs: Vec<String> = entries
            .into_iter()
            .map(|(k, v)| format!("{}={}", k, v.display()))
            .collect();
        Some(pairs.join(";"))
    }
}

fn render_dep_tree_recursive(
    dir: &Path,
    prefix: &str,
    visited: &mut std::collections::HashSet<PathBuf>,
) {
    let Ok(raw) = fs::read_to_string(dir.join("Izel.toml")) else {
        return;
    };
    let Ok(manifest) = izel_pm::manifest::parse_manifest(&raw) else {
        return;
    };
    let mut deps: Vec<_> = manifest.dependencies.into_iter().collect();
    deps.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, dep) in deps {
        match dep {
            izel_pm::Dependency::Path(raw_p) => {
                let p = izel_pm::manifest::extract_path_from_dep(&raw_p).unwrap_or(raw_p);
                let resolved = dir.join(&p);
                let canon = fs::canonicalize(&resolved).unwrap_or(resolved.clone());
                if visited.insert(canon.clone()) {
                    println!("{}├── {} (path: {})", prefix, name, p);
                    render_dep_tree_recursive(&resolved, &format!("{}│   ", prefix), visited);
                    visited.remove(&canon);
                } else {
                    println!("{}├── {} (path: {}) (cycle)", prefix, name, p);
                }
            }
            izel_pm::Dependency::Git(g) => {
                println!("{}├── {} ({})", prefix, name, g.canonical_source());
            }
            izel_pm::Dependency::Version(v) => println!("{}├── {} {}", prefix, name, v),
        }
    }
}

fn tree_izel_project(cwd: &Path) -> Result<(), String> {
    let raw = fs::read_to_string(cwd.join("Izel.toml"))
        .map_err(|e| format!("failed to read Izel.toml: {}", e))?;
    let manifest = izel_pm::manifest::parse_manifest(&raw)?;
    println!("{} v{}", manifest.package.name, manifest.package.version);
    let mut visited = std::collections::HashSet::new();
    let root_canon = fs::canonicalize(cwd).unwrap_or(cwd.to_path_buf());
    visited.insert(root_canon);
    render_dep_tree_recursive(cwd, "", &mut visited);
    Ok(())
}

fn parse_toml_string_value(raw: &str) -> Result<String, String> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut cut = raw.len();
    for (idx, ch) in raw.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_double {
            escaped = true;
        } else if ch == '"' && !in_single {
            in_double = !in_double;
        } else if ch == '\'' && !in_double {
            in_single = !in_single;
        } else if ch == '#' && !in_double && !in_single {
            cut = idx;
            break;
        }
    }
    let stripped = raw[..cut].trim();
    izel_pm::manifest::unquote_manifest_value(stripped)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreOrder {
    Min,
    Pre(String),
    Release,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SemVerPoint {
    major: u64,
    minor: u64,
    patch: u64,
    pre: PreOrder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Bound {
    Unbounded,
    Inclusive(SemVerPoint),
    Exclusive(SemVerPoint),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SemVerInterval {
    min: Bound,
    max: Bound,
}

fn parse_semver_version(raw: &str) -> Option<SemVerPoint> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let is_semver_ident_char = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let no_build = match stripped.split_once('+') {
        Some((before, build)) => {
            if build.is_empty()
                || build
                    .split('.')
                    .any(|id| id.is_empty() || !id.bytes().all(is_semver_ident_char))
            {
                return None;
            }
            before
        }
        None => stripped,
    };
    let (core, pre) = match no_build.split_once('-') {
        Some((c, p)) => {
            if p.is_empty()
                || p.split('.').any(|id| {
                    id.is_empty()
                        || !id.bytes().all(is_semver_ident_char)
                        || (id.len() > 1
                            && id.starts_with('0')
                            && id.bytes().all(|b| b.is_ascii_digit()))
                })
            {
                return None;
            }
            (c, PreOrder::Pre(p.to_string()))
        }
        None => (no_build, PreOrder::Release),
    };
    let parse_core_num = |s: &str| -> Option<u64> {
        if s.is_empty()
            || !s.bytes().all(|b| b.is_ascii_digit())
            || (s.len() > 1 && s.starts_with('0'))
        {
            return None;
        }
        s.parse().ok()
    };
    let mut parts = core.split('.');
    let major = parse_core_num(parts.next().unwrap_or(""))?;
    let minor = parse_core_num(parts.next().unwrap_or("0"))?;
    let patch = parse_core_num(parts.next().unwrap_or("0"))?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVerPoint {
        major,
        minor,
        patch,
        pre,
    })
}

fn is_numeric_ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn cmp_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = a.split('.');
    let mut ib = b.split('.');
    loop {
        match (ia.next(), ib.next()) {
            (Some(pa), Some(pb)) => {
                let ord = match (is_numeric_ident(pa), is_numeric_ident(pb)) {
                    (true, true) => pa.len().cmp(&pb.len()).then_with(|| pa.cmp(pb)),
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    (false, false) => pa.cmp(pb),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, None) => return std::cmp::Ordering::Equal,
        }
    }
}

fn cmp_semver(a: &SemVerPoint, b: &SemVerPoint) -> std::cmp::Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(|| match (&a.pre, &b.pre) {
            (PreOrder::Min, PreOrder::Min) | (PreOrder::Release, PreOrder::Release) => {
                std::cmp::Ordering::Equal
            }
            (PreOrder::Min, _) | (_, PreOrder::Release) => std::cmp::Ordering::Less,
            (PreOrder::Release, _) | (_, PreOrder::Min) => std::cmp::Ordering::Greater,
            (PreOrder::Pre(pa), PreOrder::Pre(pb)) => cmp_prerelease(pa, pb),
        })
}

fn tighter_min(a: Bound, b: Bound) -> Bound {
    match (&a, &b) {
        (Bound::Unbounded, _) => b,
        (_, Bound::Unbounded) => a,
        (Bound::Inclusive(va), Bound::Inclusive(vb))
        | (Bound::Exclusive(va), Bound::Exclusive(vb)) => {
            if cmp_semver(va, vb).is_ge() {
                a
            } else {
                b
            }
        }
        (Bound::Inclusive(va), Bound::Exclusive(vb)) => {
            if cmp_semver(va, vb).is_gt() {
                a
            } else {
                b
            }
        }
        (Bound::Exclusive(va), Bound::Inclusive(vb)) => {
            if cmp_semver(va, vb).is_ge() {
                a
            } else {
                b
            }
        }
    }
}

fn tighter_max(a: Bound, b: Bound) -> Bound {
    match (&a, &b) {
        (Bound::Unbounded, _) => b,
        (_, Bound::Unbounded) => a,
        (Bound::Inclusive(va), Bound::Inclusive(vb))
        | (Bound::Exclusive(va), Bound::Exclusive(vb)) => {
            if cmp_semver(va, vb).is_le() {
                a
            } else {
                b
            }
        }
        (Bound::Inclusive(va), Bound::Exclusive(vb)) => {
            if cmp_semver(va, vb).is_lt() {
                a
            } else {
                b
            }
        }
        (Bound::Exclusive(va), Bound::Inclusive(vb)) => {
            if cmp_semver(va, vb).is_le() {
                a
            } else {
                b
            }
        }
    }
}

fn parse_clause_interval(clause: &str) -> Option<SemVerInterval> {
    let c = clause.trim();
    if c == "*" {
        return Some(SemVerInterval {
            min: Bound::Unbounded,
            max: Bound::Unbounded,
        });
    }
    if let Some(rest) = c.strip_prefix("<=") {
        let rv = parse_semver_version(rest)?;
        return Some(SemVerInterval {
            min: Bound::Unbounded,
            max: Bound::Inclusive(rv),
        });
    }
    if let Some(rest) = c.strip_prefix(">=") {
        let rv = parse_semver_version(rest)?;
        return Some(SemVerInterval {
            min: Bound::Inclusive(rv),
            max: Bound::Unbounded,
        });
    }
    if let Some(rest) = c.strip_prefix('<') {
        let rv = parse_semver_version(rest)?;
        return Some(SemVerInterval {
            min: Bound::Unbounded,
            max: Bound::Exclusive(rv),
        });
    }
    if let Some(rest) = c.strip_prefix('>') {
        let rv = parse_semver_version(rest)?;
        return Some(SemVerInterval {
            min: Bound::Exclusive(rv),
            max: Bound::Unbounded,
        });
    }
    if let Some(rest) = c.strip_prefix('^') {
        let rv = parse_semver_version(rest)?;
        let (umaj, umin, upat) = if rv.major > 0 {
            (rv.major.saturating_add(1), 0, 0)
        } else if rv.minor > 0 {
            (0, rv.minor.saturating_add(1), 0)
        } else {
            (0, 0, rv.patch.saturating_add(1))
        };
        return Some(SemVerInterval {
            min: Bound::Inclusive(rv),
            max: Bound::Exclusive(SemVerPoint {
                major: umaj,
                minor: umin,
                patch: upat,
                pre: PreOrder::Min,
            }),
        });
    }
    if let Some(rest) = c.strip_prefix('~') {
        let rv = parse_semver_version(rest)?;
        let (umaj, umin) = if !rest.contains('.') {
            (rv.major.saturating_add(1), 0)
        } else {
            (rv.major, rv.minor.saturating_add(1))
        };
        return Some(SemVerInterval {
            min: Bound::Inclusive(rv),
            max: Bound::Exclusive(SemVerPoint {
                major: umaj,
                minor: umin,
                patch: 0,
                pre: PreOrder::Min,
            }),
        });
    }
    let exact = c.strip_prefix('=').unwrap_or(c);
    let rv = parse_semver_version(exact)?;
    Some(SemVerInterval {
        min: Bound::Inclusive(rv.clone()),
        max: Bound::Inclusive(rv),
    })
}

fn parse_semver_interval(raw: &str) -> Option<SemVerInterval> {
    let mut acc = SemVerInterval {
        min: Bound::Unbounded,
        max: Bound::Unbounded,
    };
    let mut clauses: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let mut tokens = part.split_whitespace().peekable();
        if tokens.peek().is_none() {
            continue;
        }
        while let Some(tok) = tokens.next() {
            if matches!(tok, ">=" | "<=" | ">" | "<" | "=" | "^" | "~") {
                let ver = tokens.next()?;
                clauses.push(format!("{}{}", tok, ver));
            } else {
                clauses.push(tok.to_string());
            }
        }
    }
    if clauses.is_empty() {
        return None;
    }
    for clause in &clauses {
        let next = parse_clause_interval(clause)?;
        acc.min = tighter_min(acc.min, next.min);
        acc.max = tighter_max(acc.max, next.max);
    }
    Some(acc)
}

fn intervals_overlap(a: &SemVerInterval, b: &SemVerInterval) -> bool {
    let lo = tighter_min(a.min.clone(), b.min.clone());
    let hi = tighter_max(a.max.clone(), b.max.clone());
    match (lo, hi) {
        (Bound::Unbounded, _) | (_, Bound::Unbounded) => true,
        (Bound::Inclusive(l), Bound::Inclusive(h)) => cmp_semver(&l, &h).is_le(),
        (Bound::Inclusive(l), Bound::Exclusive(h))
        | (Bound::Exclusive(l), Bound::Inclusive(h))
        | (Bound::Exclusive(l), Bound::Exclusive(h)) => cmp_semver(&l, &h).is_lt(),
    }
}

fn advisory_version_matches(pattern: &str, dep_ver: &str) -> bool {
    let p = pattern.trim();
    let d = dep_ver.trim();
    if p.is_empty() {
        return false;
    }
    if p == "*" || p == d {
        return true;
    }
    match (parse_semver_interval(p), parse_semver_interval(d)) {
        (Some(pi), Some(di)) => intervals_overlap(&pi, &di),
        _ => false,
    }
}

fn check_advisory_db_raw(
    raw: Option<&str>,
    dep_name: &str,
    dep_ver: &str,
    findings: &mut Vec<String>,
) {
    let Some(raw) = raw else {
        return;
    };
    let mut in_advisory = false;
    let mut seen_toml_section = false;
    let mut cur_pkg = String::new();
    let mut cur_ver = String::new();
    let mut cur_id = String::new();
    let mut cur_summary = String::new();
    let flush_toml = |pkg: &str, ver: &str, id: &str, sum: &str, out: &mut Vec<String>| {
        if !pkg.is_empty()
            && !id.is_empty()
            && pkg == dep_name
            && advisory_version_matches(ver, dep_ver)
        {
            let msg = format!(
                "advisory {} affects '{}@{}': {}",
                id, dep_name, dep_ver, sum
            );
            if !out.contains(&msg) {
                out.push(msg);
            }
        }
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let header = trimmed.split('#').next().unwrap_or("").trim();
        if header.starts_with('[') && header.ends_with(']') {
            flush_toml(&cur_pkg, &cur_ver, &cur_id, &cur_summary, findings);
            cur_pkg.clear();
            cur_ver.clear();
            cur_id.clear();
            cur_summary.clear();
            seen_toml_section = true;
            in_advisory = header == "[[advisory]]";
            continue;
        }
        if seen_toml_section {
            if let Some((k, v)) = trimmed.split_once('=') {
                if in_advisory {
                    let field = k.trim();
                    if matches!(field, "package" | "version" | "id" | "summary") {
                        match parse_toml_string_value(v) {
                            Ok(val) => match field {
                                "package" => cur_pkg = val,
                                "version" => cur_ver = val,
                                "id" => cur_id = val,
                                _ => cur_summary = val,
                            },
                            Err(err) => {
                                let msg = format!("invalid advisory field '{}': {}", field, err);
                                if !findings.contains(&msg) {
                                    findings.push(msg);
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }
        let parts: Vec<&str> = trimmed.splitn(4, '|').map(|s| s.trim()).collect();
        if parts.len() >= 4 && parts[0] == dep_name && advisory_version_matches(parts[1], dep_ver) {
            let msg = format!(
                "advisory {} affects '{}@{}': {}",
                parts[2], dep_name, dep_ver, parts[3]
            );
            if !findings.contains(&msg) {
                findings.push(msg);
            }
        }
    }
    flush_toml(&cur_pkg, &cur_ver, &cur_id, &cur_summary, findings);
}

fn audit_deps_recursive(
    root: &Path,
    dir: &Path,
    advisory_raw: Option<&str>,
    locked_versions: &std::collections::HashMap<String, Vec<String>>,
    visited: &mut std::collections::HashSet<PathBuf>,
    findings: &mut Vec<String>,
) -> Result<(), String> {
    let canon = fs::canonicalize(dir).unwrap_or(dir.to_path_buf());
    if !visited.insert(canon) {
        return Ok(());
    }
    let raw = fs::read_to_string(dir.join("Izel.toml"))
        .map_err(|e| format!("failed to read Izel.toml: {}", e))?;
    let manifest = izel_pm::manifest::parse_manifest(&raw)?;
    let mut deps: Vec<_> = manifest.dependencies.into_iter().collect();
    deps.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, dep) in deps {
        match dep {
            izel_pm::Dependency::Version(v) => {
                if v.trim().starts_with('{') {
                    findings.push(format!(
                        "invalid inline dependency '{}': {}",
                        name,
                        v.trim()
                    ));
                    continue;
                }
                if v.trim() == "*" {
                    findings.push(format!("unpinned wildcard version for '{}'", name));
                }
                if let Some(lvs) = locked_versions.get(&name) {
                    for lv in lvs {
                        check_advisory_db_raw(advisory_raw, &name, lv, findings);
                    }
                } else {
                    check_advisory_db_raw(advisory_raw, &name, v.trim(), findings);
                }
            }
            izel_pm::Dependency::Git(g) => {
                if g.rev.is_none() {
                    findings.push(format!("unpinned git dependency '{}' without rev", name));
                }
                let ver = g.ref_label();
                check_advisory_db_raw(advisory_raw, &name, &ver, findings);
                let cache = project_cache_dir(root);
                if let Some(git_dir) = izel_pm::lockfile::resolve_cached_git_dir(
                    cache.as_deref(),
                    &name,
                    &g.canonical_source(),
                    &ver,
                ) {
                    if fs::symlink_metadata(git_dir.join("Izel.toml")).is_ok_and(|m| m.is_file()) {
                        if let Err(err) = audit_deps_recursive(
                            root,
                            &git_dir,
                            advisory_raw,
                            locked_versions,
                            visited,
                            findings,
                        ) {
                            findings
                                .push(format!("invalid transitive manifest '{}': {}", name, err));
                        }
                    }
                }
            }
            izel_pm::Dependency::Path(raw_rel) => {
                let rel = izel_pm::manifest::extract_path_from_dep(&raw_rel).unwrap_or(raw_rel);
                if Path::new(&rel).components().any(|c| {
                    matches!(
                        c,
                        std::path::Component::ParentDir
                            | std::path::Component::RootDir
                            | std::path::Component::Prefix(_)
                    )
                }) {
                    findings.push(format!(
                        "unsafe path dependency '{}' escapes project directory: {}",
                        name, rel
                    ));
                    continue;
                }
                let mut cur = dir.to_path_buf();
                let mut has_symlink_component = false;
                for comp in Path::new(&rel).components() {
                    cur.push(comp);
                    if fs::symlink_metadata(&cur).is_ok_and(|m| m.file_type().is_symlink()) {
                        has_symlink_component = true;
                        break;
                    }
                }
                if has_symlink_component {
                    findings.push(format!(
                        "unsafe symlink in path dependency '{}': {}",
                        name, rel
                    ));
                    continue;
                }
                let target = dir.join(&rel);
                if fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir())
                    && fs::symlink_metadata(target.join("Izel.toml")).is_ok_and(|m| m.is_file())
                {
                    if let Err(err) = audit_deps_recursive(
                        root,
                        &target,
                        advisory_raw,
                        locked_versions,
                        visited,
                        findings,
                    ) {
                        findings.push(format!("invalid transitive manifest '{}': {}", name, err));
                    }
                } else {
                    findings.push(format!("missing path dependency '{}': {}", name, rel));
                }
            }
        }
    }
    Ok(())
}

fn project_cache_dir(root: &Path) -> Option<PathBuf> {
    let cache = root.join(".izel-cache");
    fs::symlink_metadata(&cache)
        .is_ok_and(|m| m.is_dir())
        .then_some(cache)
}

fn audit_izel_project(cwd: &Path) -> Result<(), String> {
    let mut locked_versions: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let lock_path = cwd.join("Izel.lock");
    match fs::read_to_string(&lock_path) {
        Ok(lock_raw) => {
            let parsed_lock = izel_pm::lockfile::parse_lockfile(&lock_raw)?;
            let cache = project_cache_dir(cwd);
            izel_pm::lockfile::verify_project_lockfile_with_content(
                cwd,
                &lock_raw,
                cache.as_deref(),
                true,
            )?;
            for pkg in parsed_lock.packages {
                locked_versions
                    .entry(pkg.name)
                    .or_default()
                    .push(pkg.version);
            }
        }
        Err(err)
            if err.kind() == std::io::ErrorKind::NotFound
                && fs::symlink_metadata(&lock_path).is_err() => {}
        Err(err) => {
            return Err(format!("failed to read {}: {}", lock_path.display(), err));
        }
    }
    let advisory_path = cwd.join("izel-advisories.toml");
    let advisory_raw = match fs::read_to_string(&advisory_path) {
        Ok(s) => Some(s),
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && advisory_path.symlink_metadata().is_err() =>
        {
            None
        }
        Err(e) => {
            return Err(format!("failed to read {}: {}", advisory_path.display(), e));
        }
    };
    let mut visited = std::collections::HashSet::new();
    let mut findings = Vec::new();
    audit_deps_recursive(
        cwd,
        cwd,
        advisory_raw.as_deref(),
        &locked_versions,
        &mut visited,
        &mut findings,
    )?;
    for (name, versions) in &locked_versions {
        for ver in versions {
            check_advisory_db_raw(advisory_raw.as_deref(), name, ver, &mut findings);
        }
    }
    let mut seen_findings = std::collections::HashSet::new();
    findings.retain(|f| seen_findings.insert(f.clone()));
    if !findings.is_empty() {
        return Err(format!("audit findings: {}", findings.join("; ")));
    }
    Ok(())
}

fn run_izelc(args: &[String]) -> Result<(), String> {
    if is_dry_run() {
        println!("DRY-RUN: izelc {}", args.join(" "));
        return Ok(());
    }

    let dep_paths = collect_izel_dep_paths(&env::current_dir().unwrap_or_default());
    for candidate in discover_izelc_candidates() {
        let mut cmd = ProcessCommand::new(&candidate);
        cmd.args(args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        if let Some(ref paths) = dep_paths {
            cmd.env("IZEL_DEP_PATHS", paths);
        }
        let status = cmd.status();

        match status {
            Ok(status) => {
                if status.success() {
                    return Ok(());
                }

                return Err(format!(
                    "{} exited with status {}",
                    candidate,
                    status
                        .code()
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "signal".to_string())
                ));
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                continue;
            }
            Err(err) => {
                return Err(format!("failed to run {}: {}", candidate, err));
            }
        }
    }

    Err(
        "failed to locate izelc executable; install izelc or set IZEL_PM_IZELC=/path/to/izelc"
            .to_string(),
    )
}

fn build_izel_project(
    release: bool,
    target: Option<String>,
    run_after_build: bool,
    incremental: bool,
) -> Result<(), String> {
    let entry = resolve_izel_entry_source()?;
    let mut args = vec![entry.to_string_lossy().to_string()];

    if release {
        args.push("-O".to_string());
        args.push("3".to_string());
    }

    if let Some(t) = target {
        args.push("--target".to_string());
        args.push(t);
    }

    if run_after_build {
        args.push("--run".to_string());
    } else if incremental {
        args.push("--incremental".to_string());
    }

    run_izelc(&args)
}

fn project_root_manifest_path() -> std::path::PathBuf {
    env::current_dir().unwrap_or_default().join("Izel.toml")
}

fn parse_section_header(line: &str) -> Option<&str> {
    let without_comment = line.split('#').next().unwrap_or(line).trim();
    if without_comment.starts_with('[') && without_comment.ends_with(']') {
        Some(without_comment)
    } else {
        None
    }
}

fn upsert_dependency(manifest_src: &str, section: &str, package: &str, value: &str) -> String {
    let mut lines: Vec<String> = manifest_src.lines().map(ToString::to_string).collect();
    let section_header = format!("[{}]", section);
    let mut sec_start = None;
    for (idx, line) in lines.iter().enumerate() {
        if parse_section_header(line) == Some(section_header.as_str()) {
            sec_start = Some(idx);
            break;
        }
    }

    if sec_start.is_none() {
        if !lines.is_empty() && !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(section_header);
        lines.push(format!("{} = {}", package, value));
        return format!("{}\n", lines.join("\n"));
    }

    let start = sec_start.expect("section start must exist");
    let mut end = lines.len();
    for (idx, line) in lines.iter().enumerate().skip(start + 1) {
        if parse_section_header(line).is_some() {
            end = idx;
            break;
        }
    }

    let key_prefix = package;
    for line in lines.iter_mut().take(end).skip(start + 1) {
        let trimmed = line.trim_start();
        if trimmed.starts_with(key_prefix)
            && trimmed[key_prefix.len()..].trim_start().starts_with('=')
        {
            *line = format!("{} = {}", package, value);
            return format!("{}\n", lines.join("\n"));
        }
    }

    lines.insert(end, format!("{} = {}", package, value));
    format!("{}\n", lines.join("\n"))
}

fn remove_dependency_from_section(manifest_src: &str, section: &str, package: &str) -> String {
    let lines: Vec<String> = manifest_src.lines().map(ToString::to_string).collect();
    let mut out = Vec::with_capacity(lines.len());
    let section_header = format!("[{}]", section);

    let mut in_section = false;
    for line in lines {
        if let Some(hdr) = parse_section_header(&line) {
            in_section = hdr == section_header.as_str();
            out.push(line);
            continue;
        }

        if in_section {
            let left = line.split('=').next().map(str::trim).unwrap_or_default();
            if left == package {
                continue;
            }
        }
        out.push(line);
    }

    format!("{}\n", out.join("\n"))
}

fn is_bad_toml_token(s: &str) -> bool {
    s.trim().is_empty()
        || s.contains('"')
        || s.contains('\n')
        || s.contains('\r')
        || s.contains('[')
        || s.contains(']')
        || s.contains('=')
        || s.contains('#')
        || s.contains("..")
        || s.contains('/')
        || s.contains('\\')
}

fn add_dependency_to_manifest(
    package: &str,
    version: Option<&str>,
    dev: bool,
) -> Result<(), String> {
    if is_bad_toml_token(package) {
        return Err(format!("invalid package name '{}'", package));
    }
    if let Some(ver) = version {
        if is_bad_toml_token(ver) {
            return Err(format!("invalid version specifier '{}'", ver));
        }
    }
    let manifest_path = project_root_manifest_path();
    let src = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read {}: {}", manifest_path.display(), e))?;
    let section = if dev {
        "dev-dependencies"
    } else {
        "dependencies"
    };
    let value = format!("\"{}\"", version.unwrap_or("*"));
    let updated = upsert_dependency(&src, section, package, &value);
    fs::write(&manifest_path, updated)
        .map_err(|e| format!("failed to write {}: {}", manifest_path.display(), e))?;
    println!(
        "Updated {}: added {} to [{}]",
        manifest_path.display(),
        package,
        section
    );
    Ok(())
}

fn remove_dependency_from_manifest(package: &str) -> Result<(), String> {
    if is_bad_toml_token(package) {
        return Err(format!("invalid package name '{}'", package));
    }
    let manifest_path = project_root_manifest_path();
    let src = match fs::read_to_string(&manifest_path) {
        Ok(s) => s,
        Err(e) => return Err(format!("failed to read {}: {}", manifest_path.display(), e)),
    };
    let without_deps = remove_dependency_from_section(&src, "dependencies", package);
    let updated = remove_dependency_from_section(&without_deps, "dev-dependencies", package);
    if updated == src {
        return Err(format!(
            "dependency '{}' not found in {}",
            package,
            manifest_path.display()
        ));
    }
    if let Err(e) = fs::write(&manifest_path, updated) {
        return Err(format!(
            "failed to write {}: {}",
            manifest_path.display(),
            e
        ));
    }
    println!("Updated {}: removed {}", manifest_path.display(), package);
    Ok(())
}

fn open_docs_if_requested(open: bool) -> Result<(), String> {
    if !open {
        return Ok(());
    }

    if is_dry_run() {
        println!("DRY-RUN: opening target/doc/index.html");
        return Ok(());
    }

    let index = Path::new("target/doc/index.html");
    if !index.exists() {
        return Err("documentation index not found at target/doc/index.html".to_string());
    }

    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = ProcessCommand::new("open");
        c.arg(index);
        c
    };

    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = ProcessCommand::new("xdg-open");
        c.arg(index);
        c
    };

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = ProcessCommand::new("cmd");
        c.args(["/C", "start", "", &index.to_string_lossy()]);
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    cmd.spawn()
        .map_err(|e| format!("failed to open docs in browser: {}", e))?;
    Ok(())
}

fn collect_iz_sources(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        let mut sorted: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        sorted.sort();
        for path in sorted {
            if path.is_dir() {
                files.extend(collect_iz_sources(&path));
            } else if path.extension().and_then(|e| e.to_str()) == Some("iz") {
                files.push(path);
            }
        }
    }
    files
}

fn parse_ast_from_file(path: &Path) -> Result<izel_parser::ast::Module, String> {
    let source = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
    let mut lexer = izel_lexer::Lexer::new(&source, izel_span::SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
        tokens.push(tok);
        if is_eof {
            break;
        }
    }
    let mut parser = izel_parser::Parser::new(tokens, source.clone());
    let cst = parser.parse_source_file();
    let lowerer = izel_ast_lower::Lowerer::new(&source);
    Ok(lowerer.lower_module(&cst))
}

fn run_izel_with_args(args: &[String]) -> Result<(), String> {
    let entry = resolve_izel_entry_source()?;
    let target_dir = Path::new("target");
    if !is_dry_run() {
        fs::create_dir_all(target_dir)
            .map_err(|e| format!("failed to create target directory: {}", e))?;
    }
    let bin_name = format!("izel-run-bin{}", std::env::consts::EXE_SUFFIX);
    let bin_path = target_dir.join(bin_name);
    let bin_str = bin_path.to_string_lossy().to_string();
    run_izelc(&[
        entry.to_string_lossy().to_string(),
        "--emit".to_string(),
        "bin".to_string(),
        "-o".to_string(),
        bin_str.clone(),
    ])?;
    if is_dry_run() {
        println!("DRY-RUN: {} {}", bin_str, args.join(" "));
        return Ok(());
    }
    run_external(&bin_str, args)
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
fn verify_lockfile_integrity(project_root: &Path) -> Result<(), String> {
    let cache = project_cache_dir(project_root);
    izel_pm::lockfile::verify_project_lockfile(project_root, cache.as_deref(), false).map(|_| ())
}

fn lock_izel_project(check: bool) -> Result<(), String> {
    let root = current_dir_or_err()?;
    let cache = project_cache_dir(&root);
    if check {
        let report = izel_pm::lockfile::verify_project_lockfile(&root, cache.as_deref(), true)?;
        println!(
            "Izel.lock verified ({} package(s), format v{}).",
            report.verified_packages, report.lockfile_version
        );
        return Ok(());
    }
    let lock = izel_pm::lockfile::generate_lockfile(&root, cache.as_deref())?;
    let rendered = izel_pm::lockfile::render_lockfile(&lock);
    let lock_path = root.join("Izel.lock");
    map_io(
        fs::write(&lock_path, rendered),
        &format!("failed to write {}", lock_path.display()),
    )?;
    println!(
        "Wrote {} ({} package(s), SHA-256 v{}).",
        lock_path.display(),
        lock.packages.len(),
        lock.version
    );
    Ok(())
}

fn verify_izel_project() -> Result<(), String> {
    let root = current_dir_or_err()?;
    let cache = project_cache_dir(&root);
    let report = izel_pm::lockfile::verify_project_lockfile(&root, cache.as_deref(), true)?;
    println!(
        "Verified Izel.lock ({} package(s), format v{}): all checksums match.",
        report.verified_packages, report.lockfile_version
    );
    Ok(())
}

fn check_izel_project(locked: bool) -> Result<(), String> {
    let cwd = Path::new(".");
    let cache = project_cache_dir(cwd);
    izel_pm::lockfile::verify_project_lockfile(cwd, cache.as_deref(), locked)?;
    let entry = resolve_izel_entry_source()?;
    run_izelc(&[
        entry.to_string_lossy().to_string(),
        "--emit".to_string(),
        "mir".to_string(),
    ])
}

fn sync_izel_lockfile() -> Result<(), String> {
    let raw =
        fs::read_to_string("Izel.toml").map_err(|e| format!("failed to read Izel.toml: {e}"))?;
    let manifest = izel_pm::manifest::parse_manifest(&raw)?;
    if manifest.package.name.trim().is_empty() {
        return Err("invalid Izel.toml: package.name must not be empty".to_string());
    }
    lock_izel_project(false)
}

fn validate_izel_publish_dry_run() -> Result<(), String> {
    let raw =
        fs::read_to_string("Izel.toml").map_err(|e| format!("failed to read Izel.toml: {e}"))?;
    let manifest = izel_pm::manifest::parse_manifest(&raw)?;
    if manifest.package.name.trim().is_empty() {
        return Err("invalid Izel.toml: package.name must not be empty".to_string());
    }
    let ver_parts: Vec<&str> = manifest.package.version.trim().split('.').collect();
    if ver_parts.len() != 3 || ver_parts.iter().any(|p| p.parse::<u64>().is_err()) {
        return Err(format!(
            "invalid Izel.toml: package.version '{}' must be a valid MAJOR.MINOR.PATCH semver",
            manifest.package.version
        ));
    }
    let _entry = resolve_izel_entry_source()?;
    let cwd = Path::new(".");
    let cache = project_cache_dir(cwd);
    let _lock = izel_pm::lockfile::generate_lockfile(cwd, cache.as_deref())?;
    Ok(())
}

fn test_izel_project(filter: Option<&str>, threads: Option<usize>) -> Result<(), String> {
    let mut files = collect_iz_sources(Path::new("tests"));
    let src_files = collect_iz_sources(Path::new("src"));
    files.extend(src_files);
    if files.is_empty() {
        if let Ok(entry) = resolve_izel_entry_source() {
            files.push(entry);
        }
    }
    let worker_count = threads.unwrap_or(1);
    if worker_count > 1 && files.len() > 1 {
        let filter_owned = filter.map(|f| f.to_string());
        for chunk in files.chunks(worker_count) {
            let mut handles = Vec::with_capacity(chunk.len());
            for file in chunk {
                let s = file.to_string_lossy().to_string();
                let mut args = vec![s, "--test".to_string()];
                if let Some(ref f) = filter_owned {
                    args.push("--test-filter".to_string());
                    args.push(f.clone());
                }
                handles.push(std::thread::spawn(move || run_izelc(&args)));
            }
            for h in handles {
                h.join().expect("test worker thread panicked")?;
            }
        }
        return Ok(());
    }
    for file in files {
        let s = file.to_string_lossy().to_string();
        let mut args = vec![s, "--test".to_string()];
        if let Some(f) = filter {
            args.push("--test-filter".to_string());
            args.push(f.to_string());
        }
        run_izelc(&args)?;
    }
    Ok(())
}

fn bench_izel_project(
    filter: Option<&str>,
    iters: Option<usize>,
    warmup: Option<usize>,
    json: bool,
) -> Result<(), String> {
    let mut files = collect_iz_sources(Path::new("benches"));
    if files.is_empty() {
        files = collect_iz_sources(Path::new("src"));
    }
    if files.is_empty() {
        if let Ok(entry) = resolve_izel_entry_source() {
            files.push(entry);
        }
    }
    for file in files {
        let s = file.to_string_lossy().to_string();
        let mut args = vec![s, "-O".to_string(), "3".to_string(), "--bench".to_string()];
        if let Some(f) = filter {
            args.push("--bench-filter".to_string());
            args.push(f.to_string());
        }
        if let Some(n) = iters {
            args.push("--bench-iters".to_string());
            args.push(n.to_string());
        }
        if let Some(w) = warmup {
            args.push("--bench-warmup".to_string());
            args.push(w.to_string());
        }
        if json {
            args.push("--bench-json".to_string());
        }
        run_izelc(&args)?;
    }
    Ok(())
}

fn fmt_izel_project(check: bool) -> Result<(), String> {
    let mut files = collect_iz_sources(Path::new("src"));
    files.extend(collect_iz_sources(Path::new("tests")));
    for file in files {
        let content = fs::read_to_string(&file)
            .map_err(|e| format!("failed to read {}: {}", file.display(), e))?;
        let formatted = izel_fmt::format_source(&content);
        if content != formatted {
            if check {
                return Err(format!("formatting check failed for {}", file.display()));
            }
            fs::write(&file, formatted)
                .map_err(|e| format!("failed to write {}: {}", file.display(), e))?;
        }
    }
    Ok(())
}

fn lint_izel_project() -> Result<(), String> {
    let manager = izel_lint::default_lint_manager();
    for file in collect_iz_sources(Path::new("src")) {
        let module = parse_ast_from_file(&file)?;
        for diag in manager.run(&module) {
            println!(
                "{}",
                format_pm_lint_diag(&file, diag.code.as_deref(), &diag.message)
            );
        }
    }
    Ok(())
}

fn doc_izel_project() -> Result<(), String> {
    let mut gen = izel_doc::DocGenerator::new();
    let mut combined = String::new();
    for file in collect_iz_sources(Path::new("src")) {
        let module = parse_ast_from_file(&file)?;
        combined.push_str(&gen.generate(&module));
        combined.push('\n');
    }
    let doc_dir = Path::new("target/doc");
    fs::create_dir_all(doc_dir)
        .map_err(|e| format!("failed to create {}: {}", doc_dir.display(), e))?;
    let html = izel_doc::DocGenerator::render_markdown_html("Izel Documentation", &combined);
    fs::write(doc_dir.join("index.html"), html)
        .map_err(|e| format!("failed to write index.html: {}", e))?;
    Ok(())
}

fn clean_izel_project() -> Result<(), String> {
    for dir_name in ["target", ".izel-cache"] {
        let dir = Path::new(dir_name);
        if dir.exists() {
            fs::remove_dir_all(dir)
                .map_err(|e| format!("failed to remove {} directory: {}", dir_name, e))?;
        }
    }
    Ok(())
}

fn execute_command(command: Command) -> Result<(), String> {
    match command {
        Command::Repl { eval } => execute_repl(eval),
        Command::Version => {
            println!("izel {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Command::Help => {
            println!("{}", usage());
            Ok(())
        }
        Command::New { name, kind } => {
            create_project(&name, kind)
                .map_err(|e| format!("failed to create project {}: {}", name, e))?;
            println!("Created Izel project: {}", name);
            Ok(())
        }
        Command::Init { kind } => {
            init_project_in_dir(Path::new("."), kind)
                .map_err(|e| format!("failed to initialize project: {}", e))?;
            println!("Initialized Izel project.");
            Ok(())
        }
        Command::Build {
            release,
            target,
            locked,
            frozen,
            incremental,
        } => {
            match detect_project_layout() {
                ProjectLayout::Cargo => {
                    let mut args = vec!["build".to_string()];
                    if release {
                        args.push("--release".to_string());
                    }
                    if frozen {
                        args.push("--frozen".to_string());
                    } else if locked {
                        args.push("--locked".to_string());
                    }
                    if let Some(t) = target {
                        args.push("--target".to_string());
                        args.push(t);
                    }
                    run_cargo(&args)?;
                }
                ProjectLayout::Izel => {
                    let cwd = Path::new(".");
                    let cache = project_cache_dir(cwd);
                    izel_pm::lockfile::verify_project_lockfile(
                        cwd,
                        cache.as_deref(),
                        locked || frozen,
                    )?;
                    build_izel_project(release, target, false, incremental)?;
                }
                ProjectLayout::Unknown => {
                    return Err(
                        "no project manifest found (expected Cargo.toml or Izel.toml)".to_string(),
                    );
                }
            }
            println!("Build finished.");
            Ok(())
        }
        Command::Run { args } => {
            match detect_project_layout() {
                ProjectLayout::Cargo => {
                    let mut cargo_args = vec!["run".to_string()];
                    if !args.is_empty() {
                        cargo_args.push("--".to_string());
                        cargo_args.extend(args);
                    }
                    run_cargo(&cargo_args)?;
                }
                ProjectLayout::Izel => {
                    if args.is_empty() {
                        build_izel_project(false, None, true, false)?;
                    } else {
                        run_izel_with_args(&args)?;
                    }
                }
                ProjectLayout::Unknown => {
                    return Err(
                        "no project manifest found (expected Cargo.toml or Izel.toml)".to_string(),
                    );
                }
            }
            println!("Run finished.");
            Ok(())
        }
        Command::Test { filter, threads } => {
            if detect_project_layout() == ProjectLayout::Izel {
                test_izel_project(filter.as_deref(), threads)?;
            } else {
                let mut args = vec!["test".to_string()];
                args.extend(filter);
                if let Some(n) = threads {
                    args.push("--".to_string());
                    args.push(format!("--test-threads={}", n));
                }
                run_cargo(&args)?;
            }
            println!("Tests finished.");
            Ok(())
        }
        Command::Bench {
            filter,
            iters,
            warmup,
            json,
        } => {
            if detect_project_layout() == ProjectLayout::Izel {
                bench_izel_project(filter.as_deref(), iters, warmup, json)?;
            } else {
                let mut args = vec!["bench".to_string()];
                args.extend(filter);
                run_cargo(&args)?;
            }
            if !json {
                println!("Bench run finished.");
            }
            Ok(())
        }
        Command::Check { locked, frozen } => {
            if detect_project_layout() == ProjectLayout::Izel {
                check_izel_project(locked || frozen)?;
            } else {
                let mut args = vec!["check".to_string()];
                if frozen {
                    args.push("--frozen".to_string());
                } else if locked {
                    args.push("--locked".to_string());
                }
                run_cargo(&args)?;
            }
            println!("Check finished.");
            Ok(())
        }
        Command::Lock { check } => lock_izel_project(check),
        Command::Verify => verify_izel_project(),
        Command::Fmt { check } => {
            if detect_project_layout() == ProjectLayout::Izel {
                fmt_izel_project(check)?;
            } else {
                let mut args = vec!["fmt".to_string()];
                if check {
                    args.push("--".to_string());
                    args.push("--check".to_string());
                }
                run_cargo(&args)?;
            }
            println!("Format task finished.");
            Ok(())
        }
        Command::Lint => {
            if detect_project_layout() == ProjectLayout::Izel {
                lint_izel_project()?;
            } else {
                let workspace_args = vec![
                    "clippy".to_string(),
                    "--workspace".to_string(),
                    "--all-targets".to_string(),
                    "--".to_string(),
                    "-D".to_string(),
                    "warnings".to_string(),
                ];
                if run_cargo(&workspace_args).is_err() {
                    run_cargo(&[
                        "clippy".to_string(),
                        "--".to_string(),
                        "-D".to_string(),
                        "warnings".to_string(),
                    ])?;
                }
            }
            println!("Lint finished.");
            Ok(())
        }
        Command::Doc { open } => {
            if detect_project_layout() == ProjectLayout::Izel {
                doc_izel_project()?;
            } else {
                run_cargo(&["doc".to_string(), "--no-deps".to_string()])?;
            }
            open_docs_if_requested(open)?;
            println!("Documentation generated.");
            Ok(())
        }
        Command::Add {
            package,
            version,
            dev,
        } => add_dependency_to_manifest(&package, version.as_deref(), dev),
        Command::Remove { package } => remove_dependency_from_manifest(&package),
        Command::Update => {
            if detect_project_layout() == ProjectLayout::Izel {
                sync_izel_lockfile()?;
            } else {
                run_cargo(&["update".to_string()])?;
            }
            println!("Update finished.");
            Ok(())
        }
        Command::Publish => {
            if detect_project_layout() == ProjectLayout::Izel {
                validate_izel_publish_dry_run()?;
            } else {
                run_cargo(&["publish".to_string(), "--dry-run".to_string()])?;
            }
            println!("Publish dry-run finished.");
            Ok(())
        }
        Command::Clean => {
            if detect_project_layout() == ProjectLayout::Izel {
                clean_izel_project()?;
            } else {
                run_cargo(&["clean".to_string()])?;
            }
            println!("Clean finished.");
            Ok(())
        }
        Command::Tree => {
            if detect_project_layout() == ProjectLayout::Izel {
                tree_izel_project(&env::current_dir().unwrap_or_default())?;
            } else {
                run_cargo(&["tree".to_string()])?;
            }
            println!("Dependency tree finished.");
            Ok(())
        }
        Command::Audit => {
            if detect_project_layout() == ProjectLayout::Izel {
                audit_izel_project(&env::current_dir().unwrap_or_default())?;
            } else if run_external("cargo", &["audit".to_string()]).is_err() {
                return Err("cargo-audit is not installed. Install with `cargo install cargo-audit --locked`".to_string());
            }
            println!("Audit finished.");
            Ok(())
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_command(&args).and_then(execute_command) {
        Ok(()) => {}
        Err(msg) => {
            eprintln!("{}\n{}", msg, usage());
            std::process::exit(2);
        }
    }
}

fn format_pm_lint_diag(file: &Path, code: Option<&str>, message: &str) -> String {
    match code {
        Some(code) => format!("{}: warning[{}]: {}", file.display(), code, message),
        None => format!("{}: warning: {}", file.display(), message),
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::{
        create_project, parse_command, split_package_spec, usage, Command, NewProjectKind,
    };
    use std::fs;
    use std::io;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_project_root(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after UNIX epoch")
            .as_nanos();
        path.push(format!("izel-pm-test-{}-{}", name, nonce));
        path
    }

    #[test]
    fn parse_help_when_no_args() {
        let got = parse_command(&[]).expect("expected help");
        assert_eq!(got, Command::Help);
    }

    #[test]
    fn parse_new_command_defaults_to_bin() {
        let got = parse_command(&["new".into(), "demo".into()]).expect("expected new");
        assert_eq!(
            got,
            Command::New {
                name: "demo".to_string(),
                kind: NewProjectKind::Bin,
            }
        );
    }

    #[test]
    fn parse_new_command_accepts_workspace_kind() {
        let got = parse_command(&["new".into(), "demo".into(), "--workspace".into()])
            .expect("expected new workspace");
        assert_eq!(
            got,
            Command::New {
                name: "demo".to_string(),
                kind: NewProjectKind::Workspace,
            }
        );
    }

    #[test]
    fn parse_build_command() {
        let got = parse_command(&["build".into()]).expect("expected build");
        assert_eq!(
            got,
            Command::Build {
                release: false,
                target: None,
                locked: false,
                frozen: false,
                incremental: false,
            }
        );
    }

    #[test]
    fn parse_build_command_with_release_and_target() {
        let got = parse_command(&[
            "build".into(),
            "--release".into(),
            "--target".into(),
            "wasm32-unknown-unknown".into(),
        ])
        .expect("expected build with options");
        assert_eq!(
            got,
            Command::Build {
                release: true,
                target: Some("wasm32-unknown-unknown".to_string()),
                locked: false,
                frozen: false,
                incremental: false,
            }
        );
    }

    #[test]
    fn parse_run_with_forwarded_args() {
        let got = parse_command(&["run".into(), "--".into(), "a".into(), "b".into()])
            .expect("expected run");
        assert_eq!(
            got,
            Command::Run {
                args: vec!["a".to_string(), "b".to_string()]
            }
        );
    }

    #[test]
    fn parse_run_without_separator_rejects_extra_args() {
        let err = parse_command(&["run".into(), "a".into(), "b".into()]).unwrap_err();
        assert_eq!(err, "usage: izel run [-- <args>]");
    }

    #[test]
    fn parse_test_with_filter_and_threads() {
        let got = parse_command(&[
            "test".into(),
            "typeck".into(),
            "--threads".into(),
            "4".into(),
        ])
        .expect("test parse");
        assert_eq!(
            got,
            Command::Test {
                filter: Some("typeck".to_string()),
                threads: Some(4),
            }
        );
    }

    #[test]
    fn parse_add_with_version_and_dev() {
        let got = parse_command(&["add".into(), "izel-http@2.1".into(), "--dev".into()])
            .expect("add parse");
        assert_eq!(
            got,
            Command::Add {
                package: "izel-http".to_string(),
                version: Some("2.1".to_string()),
                dev: true,
            }
        );
    }

    #[test]
    fn parse_misc_subcommands_and_options() {
        assert_eq!(
            parse_command(&["bench".into(), "core".into()]).unwrap(),
            Command::Bench {
                filter: Some("core".to_string()),
                iters: None,
                warmup: None,
                json: false,
            }
        );
        assert_eq!(
            parse_command(&["check".into()]).unwrap(),
            Command::Check {
                locked: false,
                frozen: false
            }
        );
        assert_eq!(
            parse_command(&["fmt".into()]).unwrap(),
            Command::Fmt { check: false }
        );
        assert_eq!(
            parse_command(&["fmt".into(), "--check".into()]).unwrap(),
            Command::Fmt { check: true }
        );
        assert_eq!(parse_command(&["lint".into()]).unwrap(), Command::Lint);
        assert_eq!(
            parse_command(&["doc".into()]).unwrap(),
            Command::Doc { open: false }
        );
        assert_eq!(
            parse_command(&["doc".into(), "--open".into()]).unwrap(),
            Command::Doc { open: true }
        );
        assert_eq!(
            parse_command(&["remove".into(), "pkg".into()]).unwrap(),
            Command::Remove {
                package: "pkg".to_string()
            }
        );
        assert_eq!(parse_command(&["update".into()]).unwrap(), Command::Update);
        assert_eq!(
            parse_command(&["publish".into()]).unwrap(),
            Command::Publish
        );
        assert_eq!(parse_command(&["clean".into()]).unwrap(), Command::Clean);
        assert_eq!(parse_command(&["tree".into()]).unwrap(), Command::Tree);
        assert_eq!(parse_command(&["audit".into()]).unwrap(), Command::Audit);
    }

    #[test]
    fn parse_new_rejects_invalid_flags_and_conflicts() {
        let bad = parse_command(&["new".into(), "demo".into(), "--bad".into()])
            .expect_err("invalid new flag must fail");
        assert!(bad.contains("usage: izel new <name>"));

        let conflict = parse_command(&[
            "new".into(),
            "demo".into(),
            "--lib".into(),
            "--workspace".into(),
        ])
        .expect_err("conflicting kind flags must fail");
        assert!(conflict.contains("choose only one"));
    }

    #[test]
    fn parse_build_rejects_invalid_forms() {
        let missing_target = parse_command(&["build".into(), "--target".into()])
            .expect_err("missing target triple must fail");
        assert!(missing_target.contains("usage: izel build"));

        let bad_flag = parse_command(&["build".into(), "--bogus".into()])
            .expect_err("unknown build flag must fail");
        assert!(bad_flag.contains("usage: izel build"));
    }

    #[test]
    fn parse_test_rejects_invalid_thread_inputs() {
        let missing = parse_command(&["test".into(), "--threads".into()])
            .expect_err("missing threads value must fail");
        assert!(missing.contains("usage: izel test"));

        let zero = parse_command(&["test".into(), "--threads".into(), "0".into()])
            .expect_err("zero threads must fail");
        assert!(zero.contains("positive integer"));

        let non_numeric = parse_command(&["test".into(), "--threads".into(), "abc".into()])
            .expect_err("non-numeric threads must fail");
        assert!(non_numeric.contains("positive integer"));

        let unknown = parse_command(&["test".into(), "--bogus".into()])
            .expect_err("unknown test arg must fail");
        assert!(unknown.contains("usage: izel test"));
    }

    #[test]
    fn parse_add_and_split_package_spec_cover_error_paths() {
        let missing_add = parse_command(&["add".into()]).expect_err("add without pkg must fail");
        assert!(missing_add.contains("usage: izel add"));

        let bad_add_flag = parse_command(&["add".into(), "demo".into(), "--bad".into()])
            .expect_err("unknown add flag must fail");
        assert!(bad_add_flag.contains("usage: izel add"));

        assert!(split_package_spec("@").is_err());
        assert!(split_package_spec("pkg@").is_err());
        assert!(split_package_spec("").is_err());
        assert_eq!(
            split_package_spec("pkg").unwrap(),
            ("pkg".to_string(), None)
        );
        assert_eq!(
            split_package_spec("pkg@1.0.0").unwrap(),
            ("pkg".to_string(), Some("1.0.0".to_string()))
        );
    }

    #[test]
    fn parse_misc_subcommands_reject_extra_arguments() {
        assert!(parse_command(&["bench".into(), "a".into(), "b".into()]).is_err());
        assert!(parse_command(&["check".into(), "x".into()]).is_err());
        assert!(parse_command(&["fmt".into(), "--bad".into()]).is_err());
        assert!(parse_command(&["lint".into(), "x".into()]).is_err());
        assert!(parse_command(&["doc".into(), "--bad".into()]).is_err());
        assert!(parse_command(&["remove".into()]).is_err());
        assert!(parse_command(&["update".into(), "x".into()]).is_err());
        assert!(parse_command(&["publish".into(), "x".into()]).is_err());
        assert!(parse_command(&["clean".into(), "x".into()]).is_err());
        assert!(parse_command(&["tree".into(), "x".into()]).is_err());
        assert!(parse_command(&["audit".into(), "x".into()]).is_err());
    }

    #[test]
    fn parse_new_requires_name_argument() {
        let missing = parse_command(&["new".into()]).expect_err("new without name must fail");
        assert!(missing.contains("usage: izel new <name>"));
    }

    #[test]
    fn parse_unknown_command_returns_error() {
        let err = parse_command(&["deploy".into()]).expect_err("unknown command should fail");
        assert!(err.contains("unknown command: deploy"));
    }

    #[test]
    fn parse_help_aliases_are_accepted() {
        assert_eq!(parse_command(&["help".into()]).unwrap(), Command::Help);
        assert_eq!(parse_command(&["--help".into()]).unwrap(), Command::Help);
        assert_eq!(parse_command(&["-h".into()]).unwrap(), Command::Help);
    }

    #[test]
    fn usage_text_lists_supported_commands() {
        let text = usage();
        assert!(text.contains("izel new <name> [--lib | --bin | --workspace]"));
        assert!(text.contains("izel build [--release] [--target <triple>]"));
        assert!(text.contains("izel run [-- <args>]"));
        assert!(text.contains("izel test [filter] [--threads <n>]"));
        assert!(text.contains("izel bench [filter]"));
        assert!(text.contains("izel add <pkg>[@<version>] [--dev]"));
    }

    #[test]
    fn create_bin_project_writes_manifest_and_main_file() {
        let root = temp_project_root("create-project");
        let root_str = root.to_string_lossy().to_string();

        create_project(&root_str, NewProjectKind::Bin).expect("project creation should succeed");

        let manifest = root.join("Izel.toml");
        let main = root.join("src/main.iz");
        assert!(manifest.exists());
        assert!(main.exists());

        let manifest_src = fs::read_to_string(&manifest).expect("manifest should be readable");
        let main_src = fs::read_to_string(&main).expect("main should be readable");

        assert!(manifest_src.contains("[package]"));
        assert!(manifest_src.contains("[dependencies]"));
        assert!(main_src.contains("forge main() -> i32"));
        assert!(main_src.contains("give 0;"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn create_lib_project_writes_library_file() {
        let root = temp_project_root("create-lib");
        let root_str = root.to_string_lossy().to_string();

        create_project(&root_str, NewProjectKind::Lib).expect("lib project creation should work");

        let manifest = root.join("Izel.toml");
        let lib = root.join("src/lib.iz");
        assert!(manifest.exists());
        assert!(lib.exists());

        let lib_src = fs::read_to_string(&lib).expect("lib should be readable");
        assert!(lib_src.contains("open forge hello()"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn create_workspace_project_writes_workspace_manifest_only() {
        let root = temp_project_root("create-workspace");
        let root_str = root.to_string_lossy().to_string();

        create_project(&root_str, NewProjectKind::Workspace)
            .expect("workspace project creation should work");

        let manifest = root.join("Izel.toml");
        let src_dir = root.join("src");
        assert!(manifest.exists());
        assert!(!src_dir.exists());

        let manifest_src = fs::read_to_string(&manifest).expect("manifest should be readable");
        assert!(manifest_src.contains("[workspace]"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn create_project_is_idempotent_for_existing_files() {
        let root = temp_project_root("idempotent");
        let src = root.join("src");
        fs::create_dir_all(&src).expect("setup src dir");

        let manifest = root.join("Izel.toml");
        let main = src.join("main.iz");
        fs::write(&manifest, "[package]\nname=\"keep\"\nversion=\"0.1.0\"\n")
            .expect("write existing manifest");
        fs::write(&main, "forge main() { give }\n").expect("write existing main");

        let root_str = root.to_string_lossy().to_string();
        create_project(&root_str, NewProjectKind::Bin)
            .expect("project creation should still succeed");

        let manifest_after = fs::read_to_string(&manifest).expect("manifest should still exist");
        let main_after = fs::read_to_string(&main).expect("main should still exist");

        assert!(manifest_after.contains("name=\"keep\""));
        assert!(main_after.contains("forge main()"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn create_lib_project_is_idempotent_for_existing_files() {
        let root = temp_project_root("idempotent-lib");
        let src = root.join("src");
        fs::create_dir_all(&src).expect("setup src dir");

        let manifest = root.join("Izel.toml");
        let lib = src.join("lib.iz");
        fs::write(&manifest, "[package]\nname=\"keep\"\nversion=\"0.1.0\"\n")
            .expect("write existing manifest");
        fs::write(&lib, "open forge existing() -> str {\n    \"keep\"\n}\n")
            .expect("write existing lib");

        let root_str = root.to_string_lossy().to_string();
        create_project(&root_str, NewProjectKind::Lib)
            .expect("project creation should still succeed");

        let manifest_after = fs::read_to_string(&manifest).expect("manifest should still exist");
        let lib_after = fs::read_to_string(&lib).expect("lib should still exist");

        assert!(manifest_after.contains("name=\"keep\""));
        assert!(lib_after.contains("open forge existing()"));

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn create_project_surfaces_manifest_write_error_for_read_only_root() {
        let root = temp_project_root("manifest-write-error");
        let src = root.join("src");
        fs::create_dir_all(&src).expect("create source directory");

        let mut root_perms = fs::metadata(&root)
            .expect("read root metadata")
            .permissions();
        root_perms.set_mode(0o555);
        fs::set_permissions(&root, root_perms).expect("set root read-only");

        let root_str = root.to_string_lossy().to_string();
        let err =
            create_project(&root_str, NewProjectKind::Bin).expect_err("manifest write should fail");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

        let mut writable = fs::metadata(&root)
            .expect("read root metadata")
            .permissions();
        writable.set_mode(0o755);
        fs::set_permissions(&root, writable).expect("restore root permissions");
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn create_project_surfaces_main_write_error_for_read_only_src() {
        let root = temp_project_root("main-write-error");
        let src = root.join("src");
        fs::create_dir_all(&src).expect("create src directory");
        fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"keep\"\nversion = \"0.1.0\"\n",
        )
        .expect("write existing manifest");

        let mut src_perms = fs::metadata(&src).expect("read src metadata").permissions();
        src_perms.set_mode(0o555);
        fs::set_permissions(&src, src_perms).expect("set src read-only");

        let root_str = root.to_string_lossy().to_string();
        let err =
            create_project(&root_str, NewProjectKind::Bin).expect_err("main write should fail");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

        let mut writable = fs::metadata(&src).expect("read src metadata").permissions();
        writable.set_mode(0o755);
        fs::set_permissions(&src, writable).expect("restore src permissions");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_izelc_candidates_handles_empty_explicit_and_existing_sibling() {
        let dir = std::env::temp_dir().join(format!(
            "izel-pm-cand-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let fake_exe = dir.join("izel");
        let fake_izelc = dir.join("izelc");
        fs::write(&fake_izelc, "").unwrap();

        let with_sibling = super::discover_izelc_candidates_with(Some("  "), Some(&fake_exe));
        assert_eq!(
            with_sibling,
            vec![
                "izelc".to_string(),
                fake_izelc.to_string_lossy().to_string()
            ]
        );
        let none_cands = super::discover_izelc_candidates_with(None, None);
        assert_eq!(none_cands, vec!["izelc".to_string()]);
        let some_cands = super::discover_izelc_candidates_with(Some("/opt/izelc"), None);
        assert_eq!(some_cands, vec!["/opt/izelc".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn run_external_reports_signal_termination() {
        let _cwd_guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let err = super::run_external("sh", &["-c".to_string(), "kill -9 $$".to_string()])
            .expect_err("signal should fail");
        assert!(err.contains("signal"), "unexpected err: {err}");
    }

    #[test]
    fn parse_bin_path_and_upsert_dependency_cover_edge_paths() {
        use super::{parse_bin_path_from_manifest, upsert_dependency};
        let manifest = concat!(
            "# comment\n",
            "[package]\n",
            "name = \"demo\"\n\n",
            "[[bin]]\n",
            "name = \"app\"\n",
            "path = \"src/custom.iz\"\n",
        );
        assert_eq!(
            parse_bin_path_from_manifest(manifest),
            Some("src/custom.iz".to_string())
        );
        assert_eq!(
            parse_bin_path_from_manifest("[package]\nname=\"x\"\n"),
            None
        );
        assert_eq!(
            parse_bin_path_from_manifest("[[bin]]\npath_no_eq\npath = \"\"\n"),
            None
        );

        let base = "[dependencies]\nfoo = \"0.1.0\"\n\n[dev-dependencies]\nbar = \"0.2.0\"\n";
        let updated = upsert_dependency(base, "dependencies", "foo", "\"1.0.0\"");
        assert!(updated.contains("foo = \"1.0.0\""));
        assert!(!updated.contains("foo = \"0.1.0\""));

        let appended = upsert_dependency(
            "[package]\nname = \"x\"",
            "dependencies",
            "baz",
            "\"0.3.0\"",
        );
        assert!(appended.contains("[dependencies]\nbaz = \"0.3.0\""));

        let appended_blank = upsert_dependency(
            "[package]\nname = \"x\"\n\n",
            "dependencies",
            "qux",
            "\"0.4.0\"",
        );
        assert!(appended_blank.contains("[dependencies]\nqux = \"0.4.0\""));
    }

    #[cfg(unix)]
    #[test]
    fn run_external_handles_success_failure_and_missing_binary() {
        let _cwd_guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use super::run_external;
        assert!(run_external("true", &[]).is_ok());
        let fail = run_external("false", &[]).expect_err("false should fail");
        assert!(fail.contains("exited with status"));
        let missing = run_external("izel_definitely_missing_bin_12345", &[])
            .expect_err("missing binary should fail");
        assert!(missing.contains("failed to run"));
    }

    #[test]
    fn parse_and_execute_version_command() {
        assert_eq!(
            parse_command(&["version".to_string()]),
            Ok(Command::Version)
        );
        assert_eq!(
            parse_command(&["--version".to_string()]),
            Ok(Command::Version)
        );
        assert_eq!(parse_command(&["-V".to_string()]), Ok(Command::Version));
        assert_eq!(super::execute_command(Command::Version), Ok(()));
    }

    #[test]
    fn verify_lockfile_integrity_validates_matching_and_mismatched_locks() {
        let dir = std::env::temp_dir().join(format!("izel_pm_lock_verify_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.15.0\"\n",
        )
        .unwrap();

        // Missing lockfile is allowed.
        assert!(super::verify_lockfile_integrity(&dir).is_ok());

        // Matching lockfile passes.
        fs::write(
            dir.join("Izel.lock"),
            "version = 1\n[[package]]\nname = \"demo\"\nversion = \"0.15.0\"\n",
        )
        .unwrap();
        assert!(super::verify_lockfile_integrity(&dir).is_ok());

        // Mismatched version fails cleanly.
        fs::write(
            dir.join("Izel.lock"),
            "version = 1\n[[package]]\nname = \"demo\"\nversion = \"0.14.0\"\n",
        )
        .unwrap();
        let err = super::verify_lockfile_integrity(&dir).unwrap_err();
        assert!(err.contains("version mismatch"), "err: {err}");

        // Cross-entry false positive: dep has 0.15.0 while root demo has 0.14.0 -> must fail.
        fs::write(
            dir.join("Izel.lock"),
            "version = 1\n[[package]]\nname = \"demo\"\nversion = \"0.14.0\"\n[[package]]\nname = \"dep\"\nversion = \"0.15.0\"\n",
        )
        .unwrap();
        let err2 = super::verify_lockfile_integrity(&dir).unwrap_err();
        assert!(err2.contains("version mismatch"), "err2: {err2}");

        // Checksum mismatch fails cleanly.
        fs::write(
            dir.join("Izel.lock"),
            "version = 1\n[[package]]\nname = \"demo\"\nversion = \"0.15.0\"\nsource = \"registry\"\nchecksum = \"fnv1a64:0000000000000000\"\n",
        )
        .unwrap();
        let err3 = super::verify_lockfile_integrity(&dir).unwrap_err();
        assert!(err3.contains("checksum mismatch"), "err3: {err3}");

        // Workspace manifest without [package] passes.
        fs::write(dir.join("Izel.toml"), "[workspace]\nmembers = [\"a\"]\n").unwrap();
        fs::write(
            dir.join("Izel.lock"),
            "version = 1\n[[package]]\nname = \"a\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        assert!(super::verify_lockfile_integrity(&dir).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_v027_cli_commands_and_flags() {
        assert_eq!(
            parse_command(&["lock".to_string()]),
            Ok(Command::Lock { check: false })
        );
        assert_eq!(
            parse_command(&["lock".to_string(), "--check".to_string()]),
            Ok(Command::Lock { check: true })
        );
        assert_eq!(parse_command(&["verify".to_string()]), Ok(Command::Verify));
        assert_eq!(
            parse_command(&[
                "build".to_string(),
                "--frozen".to_string(),
                "--incremental".to_string()
            ]),
            Ok(Command::Build {
                release: false,
                target: None,
                locked: true,
                frozen: true,
                incremental: true,
            })
        );
        assert_eq!(
            parse_command(&["check".to_string(), "--frozen".to_string()]),
            Ok(Command::Check {
                locked: true,
                frozen: true,
            })
        );
        assert_eq!(
            parse_command(&[
                "bench".to_string(),
                "--json".to_string(),
                "--iters".to_string(),
                "25".to_string(),
                "--warmup".to_string(),
                "3".to_string(),
                "sum".to_string(),
            ]),
            Ok(Command::Bench {
                filter: Some("sum".to_string()),
                iters: Some(25),
                warmup: Some(3),
                json: true,
            })
        );
        assert!(
            parse_command(&["bench".to_string(), "--iters".to_string(), "0".to_string()]).is_err()
        );
        let build_err = parse_command(&["build".to_string(), "--unknown".to_string()]).unwrap_err();
        assert!(build_err.contains("[--incremental]"), "err: {}", build_err);
    }

    #[test]
    fn test_v0292_pm_bench_args_and_invalid_project_name() {
        assert!(parse_command(&["bench".into(), "--iters".into()]).is_err());
        assert!(parse_command(&["bench".into(), "--iters".into(), "abc".into()]).is_err());
        assert!(parse_command(&["bench".into(), "--iters".into(), "0".into()]).is_err());
        assert!(parse_command(&["bench".into(), "--warmup".into()]).is_err());
        assert!(parse_command(&["bench".into(), "--warmup".into(), "xyz".into()]).is_err());
        assert!(parse_command(&[
            "bench".into(),
            "filt".into(),
            "--iters".into(),
            "5".into(),
            "--warmup".into(),
            "2".into(),
            "--json".into(),
        ])
        .is_ok());
        assert!(create_project("../bad_name", NewProjectKind::Bin).is_err());
    }

    #[test]
    fn test_v0292_pm_lock_verify_errors_unsafe_bin_and_add_validation() {
        assert!(parse_command(&["lock".into(), "--bogus".into()]).is_err());
        assert!(parse_command(&["verify".into(), "extra".into()]).is_err());
        let cmd = parse_command(&["build".into(), "--locked".into()]).unwrap();
        assert!(matches!(cmd, Command::Build { locked: true, .. }));
        assert!(crate::execute_command(Command::Add {
            package: "bad\"pkg".into(),
            version: Some("1.0".into()),
            dev: false,
        })
        .is_err());
        assert!(crate::execute_command(Command::Add {
            package: "good_pkg".into(),
            version: Some("1.0\"bad".into()),
            dev: false,
        })
        .is_err());
    }

    #[test]
    fn parse_repl_command_handles_interactive_and_eval_modes() {
        assert_eq!(
            parse_command(&["repl".to_string()]),
            Ok(Command::Repl { eval: None })
        );
        assert_eq!(
            parse_command(&[
                "repl".to_string(),
                "--eval".to_string(),
                "1 + 2".to_string()
            ]),
            Ok(Command::Repl {
                eval: Some("1 + 2".to_string())
            })
        );
        assert_eq!(
            parse_command(&["repl".to_string(), "-e".to_string(), "42".to_string()]),
            Ok(Command::Repl {
                eval: Some("42".to_string())
            })
        );
        assert!(
            parse_command(&["repl".to_string(), "--eval".to_string(), " ".to_string()]).is_err()
        );
        assert!(parse_command(&["repl".to_string(), "--bad".to_string()]).is_err());
    }

    #[test]
    fn run_repl_loop_handles_commands_state_and_errors() {
        let input = r#"
:help
draw std/math
forge add(a: int, b: int) -> int { give a + b; }
let x = 40
add(x, 2)
"hello"
println_int(7)
:vars
:load /nonexistent/repl_missing.iz
:clear
:vars
:quit
"#;
        let mut out = Vec::new();
        let mut r1 = std::io::Cursor::new(input.as_bytes());
        let mut f1 = |src: &str| {
            if src.contains("println_int(add(x, 2))") {
                Ok("42\n".to_string())
            } else if src.contains("println(\"hello\")") {
                Ok("hello\n".to_string())
            } else {
                Ok(String::new())
            }
        };
        let res = super::run_repl_loop(&mut r1, &mut out, &mut f1);
        assert!(res.is_ok());
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Commands: :help, :vars, :clear, :load <file>, :quit"));
        assert!(text.contains("42\n"));
        assert!(text.contains("hello\n"));
        assert!(text.contains("imports: 1, defs: 1, stmts: 1"));
        assert!(text.contains("Session cleared."));
        assert!(text.contains("imports: 0, defs: 0, stmts: 0"));
        assert!(text.contains("failed to load"));

        // Verify extract_jit_stdout trims compiler banner
        let sample =
            "banner\n--- JIT Execution ---\nJIT Exit Code: 0\n----------------------\n99\n";
        assert_eq!(super::extract_jit_stdout(sample), "99\n");
        assert_eq!(super::extract_jit_stdout("plain"), "plain");

        // Verify rollback on eval error
        let mut err_out = Vec::new();
        let err_input = "draw std/bad
forge bad() {}
let y = bad
:exit
";
        super::run_repl_loop(
            &mut std::io::Cursor::new(err_input.as_bytes()),
            &mut err_out,
            &mut |_| Err("compile error".to_string()),
        )
        .unwrap();
        let err_text = String::from_utf8(err_out).unwrap();
        assert!(err_text.contains("error: compile error"));

        // Cover :load on an existing file, explicit draw std/io, let with ';', println without ';', and EOF
        let tmp_load =
            std::env::temp_dir().join(format!("izel_repl_load_{}.iz", std::process::id()));
        std::fs::write(&tmp_load, "forge helper() -> int { give 1; }\n").unwrap();
        let eof_input = format!(
            "draw std/io\n:load {}\nlet z = 1;\nprintln(\"ok\")\n",
            tmp_load.display()
        );
        let mut eof_out = Vec::new();
        super::run_repl_loop(
            &mut std::io::Cursor::new(eof_input.as_bytes()),
            &mut eof_out,
            &mut |_| Ok(String::new()),
        )
        .unwrap();
        let _ = std::fs::remove_file(&tmp_load);
        let eof_text = String::from_utf8(eof_out).unwrap();
        assert!(eof_text.contains("Loaded "));
    }

    #[test]
    fn run_repl_loop_propagates_reader_error() {
        struct FailingReader;
        impl std::io::Read for FailingReader {
            fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("simulated repl read error"))
            }
        }
        impl std::io::BufRead for FailingReader {
            fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
                Err(std::io::Error::other("simulated repl read error"))
            }
            fn consume(&mut self, _amt: usize) {}
        }
        let mut out = Vec::new();
        let err = super::run_repl_loop(&mut FailingReader, &mut out, &mut |_| Ok(String::new()))
            .unwrap_err();
        assert!(err.contains("failed to read repl input"));
    }

    #[test]
    fn pm_main_edge_branches_repl_and_validation() {
        // format_repl_stmt edge branches
        assert_eq!(
            super::format_repl_stmt("print(1)"),
            (false, "print(1);".to_string())
        );
        assert_eq!(
            super::format_repl_stmt("println_f64(1.5)"),
            (false, "println_f64(1.5);".to_string())
        );
        assert_eq!(
            super::format_repl_stmt("eprintln(\"x\")"),
            (false, "eprintln(\"x\");".to_string())
        );
        assert_eq!(
            super::format_repl_stmt("foo();"),
            (false, "foo();".to_string())
        );
        assert_eq!(
            super::format_repl_stmt("\"unterminated"),
            (false, "println_int(\"unterminated);".to_string())
        );

        // run_repl_loop struct and enum definitions
        let mut out = Vec::new();
        super::run_repl_loop(
            &mut std::io::Cursor::new(
                b"struct Point { x: int }\nenum Color { Red }\n:quit\n".as_slice(),
            ),
            &mut out,
            &mut |_| Ok(String::new()),
        )
        .unwrap();

        // create_project invalid name characters
        for bad in ["", "a\"b", "a\nb", "a\rb", "a[b", "a]b", "a=b"] {
            assert!(super::create_project(bad, super::NewProjectKind::Bin).is_err());
        }

        // add_dependency_to_manifest invalid characters
        for bad in [
            "", "a\nb", "a\rb", "a[b", "a]b", "a=b", "a#b", "a..b", "a/b", r"a\b",
        ] {
            assert!(super::add_dependency_to_manifest(bad, None, false).is_err());
        }

        // Extra-arg rejections for check, lock, fmt, doc, repl, bench
        for argv in [
            vec!["check", "--locked", "extra"],
            vec!["check", "--frozen", "extra"],
            vec!["lock", "--check", "extra"],
            vec!["fmt", "--check", "extra"],
            vec!["doc", "--open", "extra"],
            vec!["repl", "--bogus", "1+1"],
            vec!["bench", "f1", "f2"],
        ] {
            let owned: Vec<String> = argv.into_iter().map(String::from).collect();
            assert!(super::parse_command(&owned).is_err());
        }

        // parse_bin_path_from_manifest with unclosed '[' line
        assert_eq!(
            super::parse_bin_path_from_manifest("[[bin]]\n[unclosed\npath = \"src/a.iz\"\n")
                .as_deref(),
            Some("src/a.iz")
        );

        // discover_izelc_candidates_with nonexistent sibling exe
        let cands = super::discover_izelc_candidates_with(
            None,
            Some(std::path::Path::new("/nonexistent_dir_izel_pm/izel")),
        );
        assert_eq!(cands.len(), 1);

        // upsert_dependency edge cases: empty manifest, unclosed '[', prefix collision
        let u1 = super::upsert_dependency("", "dependencies", "foo", "\"1.0\"");
        assert!(u1.contains("[dependencies]\nfoo = \"1.0\""));
        let u2 = super::upsert_dependency(
            "[dependencies]\n[unclosed\nfoo_bar = \"0.1\"\n",
            "dependencies",
            "foo",
            "\"1.0\"",
        );
        assert!(u2.contains("foo = \"1.0\"") && u2.contains("foo_bar = \"0.1\""));

        // remove_dependency_from_section with unclosed '['
        let r1 = super::remove_dependency_from_section(
            "[dependencies]\n[unclosed\nfoo = \"1.0\"\n",
            "dependencies",
            "foo",
        );
        assert!(!r1.contains("foo =") && r1.contains("[unclosed"));

        // Wave 5D-1: cover pure CLI parsing, REPL session/rendering, package spec, and TOML helpers
        for argv in [
            vec!["izel", "version"],
            vec!["izel", "-V"],
            vec!["izel", "--version"],
            vec!["izel", "help"],
            vec!["izel", "-h"],
            vec!["izel", "--help"],
            vec!["izel", "lock", "--check"],
            vec!["izel", "lock", "--bad"],
            vec!["izel", "verify", "extra"],
            vec!["izel", "repl", "-e", "1+1"],
            vec!["izel", "repl", "--eval", "   "],
            vec!["izel", "repl", "--bad"],
            vec!["izel", "new"],
            vec!["izel", "bench", "--iters"],
            vec!["izel", "bench", "--iters", "0"],
            vec!["izel", "bench", "--iters", "abc"],
            vec!["izel", "bench", "--warmup"],
            vec!["izel", "bench", "--warmup", "abc"],
            vec!["izel", "bench", "my_bench", "extra_filter"],
            vec!["izel", "run", "--", "a"],
            vec!["izel", "build", "--locked"],
            vec!["izel", "build", "--frozen"],
            vec!["izel", "fmt", "--check"],
            vec!["izel", "doc", "--open"],
        ] {
            let args: Vec<String> = argv.into_iter().map(String::from).collect();
            let _ = super::parse_command(&args[1..]);
        }

        // REPL helpers: render_source with/without std/io, strip_banner, wrap_repl_input, run_repl_loop
        let mut sess = super::ReplSession::default();
        sess.imports.push("draw std/io".to_string());
        sess.imports.push("draw std/math".to_string());
        let rendered = sess.render_source(Some("println(1);"));
        assert!(rendered.contains("draw std/math"));
        assert!(sess.render_source(None).contains("forge main"));
        assert_eq!(
            super::extract_jit_stdout("prefix\n----------------------\n42\n"),
            "42\n"
        );
        for inp in [
            "let x = 1",
            "let y = 2;",
            "print(1)",
            "println(1);",
            "println_int(1)",
            "println_f64(1.0)",
            "eprintln(1)",
            "\"hello\"",
            "1 + 2",
        ] {
            let _ = super::format_repl_stmt(inp);
        }
        let mut out_buf = Vec::new();
        let repl_input = "\ndraw std/math\nforge helper() -> i64 { 1 }\nstruct S { x: i64 }\nenum E { A }\n:load /nonexistent_w5d1.iz\n1 + 2\n:exit\n";
        let _ = super::run_repl_loop(
            &mut std::io::Cursor::new(repl_input.as_bytes()),
            &mut out_buf,
            &mut |src| {
                if src.contains("std/math") || src.contains("struct S") || src.contains("1 + 2") {
                    Err("sim err".to_string())
                } else {
                    Ok(String::new())
                }
            },
        );
        // Also EOF without :quit
        let mut out_buf2 = Vec::new();
        let _ = super::run_repl_loop(&mut std::io::Cursor::new(b""), &mut out_buf2, &mut |_| {
            Ok("ok".into())
        });

        // parse_package_spec & validate_package_and_version & scaffold_project error/existing paths
        for spec in ["", "@1.0", "pkg@", "pkg@1.0.0"] {
            let _ = super::split_package_spec(spec);
        }
        for bad_pkg in [
            "", "a\"b", "a\nb", "a\rb", "a[b", "a]b", "a=b", "a#b", "a..b", "a/b",
        ] {
            assert!(super::add_dependency_to_manifest(bad_pkg, Some("1.0"), false).is_err());
        }
        assert!(super::add_dependency_to_manifest("good", Some("1\"0"), false).is_err());
        assert!(super::create_project("bad\"name", super::NewProjectKind::Bin).is_err());
        assert!(super::create_project("", super::NewProjectKind::Bin).is_err());

        // upsert_dependency_in_section with following section and existing key update
        let up = super::upsert_dependency(
            "[dependencies]\nfoo = \"0.1\"\n[dev-dependencies]\nbar = \"0.2\"\n",
            "dependencies",
            "foo",
            "\"1.0\"",
        );
        assert!(up.contains("foo = \"1.0\""));
    }

    static CWD_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn wave9_pm_remaining_branches() {
        let _cwd_guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // L659 F: bench with two positional filter args
        let args: Vec<String> = ["bench", "first_filter", "second_filter"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(super::parse_command(&args).is_err());

        // L1005 F: build_izel_project with incremental=true and run_after_build=true
        let tmp = std::env::temp_dir().join(format!("izel_pm_w9_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("src")).unwrap();
        std::fs::write(
            tmp.join("Izel.toml"),
            "[package]\nname = \"w9_pm\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(tmp.join("src/main.iz"), "forge main() -> i64 { 0 }\n").unwrap();
        let orig = std::env::current_dir().unwrap();
        let _ = std::env::set_current_dir(&tmp);
        let _ = super::build_izel_project(false, None, true, true);
        let _ = std::env::set_current_dir(&orig);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wave10_pm_main_remaining_branches() {
        let _cwd_guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // parse_command: run with non-'--' arg rejects extra args, and check --locked (L131 T)
        assert!(super::parse_command(&["run".into(), "foo".into()]).is_err());
        assert!(matches!(
            super::parse_command(&["check".into(), "--locked".into()]).unwrap(),
            super::Command::Check {
                locked: true,
                frozen: false
            }
        ));

        // parse_bench_command: two positional filters & unknown short flag '-x' (L661 F)
        assert!(super::parse_bench_command(&["bench".into(), "foo".into(), "bar".into()]).is_err());
        assert!(super::parse_bench_command(&["bench".into(), "-x".into()]).is_err());

        // remove_dependency_from_section: line starting with '[' not ending with ']' (L1074 F)
        let out = super::remove_dependency_from_section(
            r#"[broken
[dependencies]
foo = "1.0"
"#,
            "dependencies",
            "foo",
        );
        assert!(out.contains("[broken"));
        assert!(!out.contains("foo = "));

        // add_dependency_to_manifest: bad package name (L1112 T), bad version (L1116 T), and valid (L1112 F, L1116 F)
        assert!(super::add_dependency_to_manifest("bad/pkg", None, false).is_err());
        assert!(super::add_dependency_to_manifest("ok_pkg", Some("bad=ver"), false).is_err());
        let orig = std::env::current_dir().unwrap();
        let tmp_pm = std::env::temp_dir().join(format!("izel_w10d_pm_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_pm);
        std::fs::create_dir_all(&tmp_pm).unwrap();
        std::fs::write(
            tmp_pm.join("Izel.toml"),
            "[package]\nname = \"w10\"\nversion = \"0.1.0\"\n[dependencies]\n",
        )
        .unwrap();
        std::fs::create_dir_all(tmp_pm.join("src")).unwrap();
        std::fs::write(tmp_pm.join("src/main.iz"), "forge main() -> i32 { 0 }\n").unwrap();
        std::env::set_current_dir(&tmp_pm).unwrap();
        assert!(super::add_dependency_to_manifest("ok_pkg", Some("1.0.0"), false).is_ok());
        assert!(super::add_dependency_to_manifest("ok_dev", None, true).is_ok());
        unsafe { std::env::set_var("IZEL_PM_DRY_RUN", "1") };
        let _ = super::build_izel_project(false, None, true, true);
        let _ = super::build_izel_project(false, None, true, false);
        unsafe { std::env::remove_var("IZEL_PM_DRY_RUN") };
        std::env::set_current_dir(&orig).unwrap();
        // Wave 11: close all remaining branches & regions in izel_pm/src/main.rs
        assert!(super::parse_command(&["run".to_string(), "arg1".to_string()]).is_err());
        assert!(super::parse_new_command(&[]).is_err());
        assert!(super::execute_command(super::Command::Version).is_ok());
        assert_eq!(
            super::format_pm_lint_diag(std::path::Path::new("a.iz"), None, "msg"),
            "a.iz: warning: msg"
        );
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        let _ = super::detect_project_layout();
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        assert!(super::resolve_izel_entry_source().is_err());
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        assert!(super::lock_izel_project(false).is_err());
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        assert!(super::verify_izel_project().is_err());

        let _ = super::eval_izel_source_with_izelc("forge main() -> i32 { 0 }");
        super::FORCE_PM_REPL_WRITE_FAIL.with(|c| c.set(true));
        assert!(super::eval_izel_source_with_izelc("forge main() -> i32 { 0 }").is_err());

        let cp_dir = std::env::temp_dir().join(format!("izel_w11_cp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cp_dir);
        std::fs::create_dir_all(&cp_dir).unwrap();
        let file_blocker = cp_dir.join("blocker");
        std::fs::write(&file_blocker, b"x").unwrap();
        assert!(super::create_project(
            file_blocker.join("sub").to_str().unwrap(),
            super::NewProjectKind::Bin
        )
        .is_err());
        let ws_bad = cp_dir.join("ws_bad");
        std::fs::create_dir_all(&ws_bad).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&ws_bad, std::fs::Permissions::from_mode(0o555));
            assert!(super::create_project(
                ws_bad.to_str().unwrap(),
                super::NewProjectKind::Workspace
            )
            .is_err());
            let _ = std::fs::set_permissions(&ws_bad, std::fs::Permissions::from_mode(0o755));
        }
        let lib_bad = cp_dir.join("lib_bad");
        std::fs::create_dir_all(&lib_bad).unwrap();
        std::fs::write(lib_bad.join("src"), b"x").unwrap();
        assert!(
            super::create_project(lib_bad.to_str().unwrap(), super::NewProjectKind::Lib).is_err()
        );
        let bin_bad = cp_dir.join("bin_bad");
        std::fs::create_dir_all(&bin_bad).unwrap();
        std::fs::write(bin_bad.join("src"), b"x").unwrap();
        assert!(
            super::create_project(bin_bad.to_str().unwrap(), super::NewProjectKind::Bin).is_err()
        );
        let main_dir_bad = cp_dir.join("main_dir_bad");
        std::fs::create_dir_all(main_dir_bad.join("src")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                main_dir_bad.join("src"),
                std::fs::Permissions::from_mode(0o555),
            );
            assert!(super::create_project(
                main_dir_bad.to_str().unwrap(),
                super::NewProjectKind::Bin
            )
            .is_err());
            let _ = std::fs::set_permissions(
                main_dir_bad.join("src"),
                std::fs::Permissions::from_mode(0o755),
            );
        }

        let err_dir = cp_dir.join("err_proj");
        std::fs::create_dir_all(&err_dir).unwrap();
        std::env::set_current_dir(&err_dir).unwrap();
        assert!(super::run_izel_with_args(&[]).is_err());
        assert!(super::check_izel_project(false).is_err());
        assert!(super::lock_izel_project(true).is_err());
        assert!(super::lock_izel_project(false).is_err());
        std::fs::write(
            err_dir.join("Izel.toml"),
            "[package]\nname = \"e\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(err_dir.join("Izel.lock")).unwrap();
        assert!(super::lock_izel_project(false).is_err());
        let _ = std::fs::remove_dir_all(err_dir.join("Izel.lock"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                err_dir.join("Izel.toml"),
                std::fs::Permissions::from_mode(0o000),
            );
            assert!(super::add_dependency_to_manifest("ok_pkg", Some("1.0.0"), false).is_err());
            let _ = std::fs::set_permissions(
                err_dir.join("Izel.toml"),
                std::fs::Permissions::from_mode(0o444),
            );
            assert!(super::add_dependency_to_manifest("ok_pkg", Some("1.0.0"), false).is_err());
            let _ = std::fs::set_permissions(
                err_dir.join("Izel.toml"),
                std::fs::Permissions::from_mode(0o644),
            );
            std::fs::create_dir_all(err_dir.join("src")).unwrap();
            let bad_iz = err_dir.join("src").join("bad.iz");
            std::fs::write(&bad_iz, "forge main() {}").unwrap();
            let _ = std::fs::set_permissions(&bad_iz, std::fs::Permissions::from_mode(0o000));
            assert!(super::doc_izel_project().is_err());
            let _ = std::fs::set_permissions(&bad_iz, std::fs::Permissions::from_mode(0o644));
        }

        let iz_err = cp_dir.join("iz_exec_err");
        std::fs::create_dir_all(iz_err.join("src")).unwrap();
        std::fs::write(
            iz_err.join("Izel.toml"),
            "[package]\nname = \"e\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            iz_err.join("src").join("main.iz"),
            "forge main() -> i32 { 0 }\n",
        )
        .unwrap();
        std::env::set_current_dir(&iz_err).unwrap();
        let orig_path = std::env::var_os("PATH");
        let orig_izelc = std::env::var_os("IZELC_BIN");
        unsafe {
            std::env::set_var("IZELC_BIN", "/nonexistent/izelc_w11");
            std::env::set_var("PATH", "/nonexistent_w11_path");
        }
        assert!(super::run_izel_with_args(&[]).is_err());
        assert!(super::test_izel_project(None, None).is_err());
        assert!(super::bench_izel_project(None, None, None, false).is_err());
        assert!(super::execute_command(super::Command::Build {
            release: false,
            target: None,
            incremental: false,
            locked: true,
            frozen: false,
        })
        .is_err());
        assert!(super::execute_command(super::Command::Build {
            release: false,
            target: None,
            incremental: true,
            locked: false,
            frozen: false,
        })
        .is_err());
        assert!(super::execute_command(super::Command::Test {
            filter: None,
            threads: None
        })
        .is_err());
        assert!(super::execute_command(super::Command::Bench {
            filter: None,
            iters: None,
            warmup: None,
            json: false,
        })
        .is_err());

        let cg_err = cp_dir.join("cg_exec_err");
        std::fs::create_dir_all(&cg_err).unwrap();
        std::fs::write(cg_err.join("Cargo.toml"), "[package]\nname = \"c\"\n").unwrap();
        std::env::set_current_dir(&cg_err).unwrap();
        for cmd in [
            super::Command::Build {
                release: false,
                target: None,
                incremental: false,
                locked: false,
                frozen: false,
            },
            super::Command::Test {
                filter: None,
                threads: None,
            },
            super::Command::Bench {
                filter: None,
                iters: None,
                warmup: None,
                json: false,
            },
            super::Command::Fmt { check: false },
            super::Command::Lint,
            super::Command::Doc { open: false },
            super::Command::Update,
            super::Command::Publish,
            super::Command::Clean,
            super::Command::Tree,
        ] {
            assert!(super::execute_command(cmd).is_err());
        }

        unsafe {
            match orig_path {
                Some(v) => std::env::set_var("PATH", v),
                None => std::env::remove_var("PATH"),
            }
            match orig_izelc {
                Some(v) => std::env::set_var("IZELC_BIN", v),
                None => std::env::remove_var("IZELC_BIN"),
            }
        }
        std::env::set_current_dir(&orig).unwrap();
        let _ = std::fs::remove_dir_all(&cp_dir);
        let _ = std::fs::remove_dir_all(&tmp_pm);
    }

    #[test]
    fn test_w11d_pm_remaining_edges() {
        let _cwd_guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let orig_dir = std::env::current_dir().unwrap();
        let orig_dry = std::env::var_os("IZEL_PM_DRY_RUN");
        let orig_path = std::env::var_os("PATH");
        let orig_izelc = std::env::var_os("IZELC_BIN");

        // run with arg that is not "--" returns usage error
        assert!(parse_command(&["run".to_string(), "foo".to_string()]).is_err());
        // L540: parse_new_command with len < 2
        assert!(super::parse_new_command(&["new".to_string()]).is_err());

        // format_pm_lint_diag both Some and None
        assert_eq!(
            super::format_pm_lint_diag(std::path::Path::new("a.iz"), Some("W001"), "m"),
            "a.iz: warning[W001]: m"
        );
        assert_eq!(
            super::format_pm_lint_diag(std::path::Path::new("a.iz"), None, "m"),
            "a.iz: warning: m"
        );

        // L1482-1483: execute_command(Command::Version)
        assert!(super::execute_command(Command::Version).is_ok());

        // L373 & L394: eval_izel_source_with_izelc failpoints (thread-local, deterministic!)
        unsafe {
            std::env::remove_var("IZEL_PM_DRY_RUN");
            std::env::set_var("PATH", "");
            std::env::remove_var("IZELC_BIN");
        }
        assert!(super::eval_izel_source_with_izelc("forge main() {}").is_err());
        super::FORCE_PM_REPL_WRITE_FAIL.with(|c| c.set(true));
        assert!(super::eval_izel_source_with_izelc("forge main() {}").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let orig_pm_izelc = std::env::var("IZEL_PM_IZELC").ok();
            let eval_dir =
                std::env::temp_dir().join(format!("izel_w11g_eval_{}", std::process::id()));
            let _ = fs::remove_dir_all(&eval_dir);
            fs::create_dir_all(&eval_dir).unwrap();
            let make_script = |name: &str, body: &str| {
                let sp = eval_dir.join(name);
                fs::write(&sp, body).unwrap();
                let mut perms = fs::metadata(&sp).unwrap().permissions();
                perms.set_mode(0o755);
                fs::set_permissions(&sp, perms).unwrap();
                sp
            };
            let ok_sh = make_script(
                "fake_izelc_ok.sh",
                "#!/bin/sh
echo 42
exit 0
",
            );
            let err_se = make_script(
                "fake_izelc_se.sh",
                "#!/bin/sh
echo boom >&2
exit 1
",
            );
            let err_so = make_script(
                "fake_izelc_so.sh",
                "#!/bin/sh
echo out_err
exit 1
",
            );
            unsafe {
                std::env::set_var("IZEL_PM_IZELC", &ok_sh);
            }
            assert_eq!(
                super::eval_izel_source_with_izelc("forge main() {}").unwrap(),
                "42\n"
            );
            unsafe {
                std::env::set_var("IZEL_PM_IZELC", &err_se);
            }
            assert_eq!(
                super::eval_izel_source_with_izelc("forge main() {}").unwrap_err(),
                "boom"
            );
            unsafe {
                std::env::set_var("IZEL_PM_IZELC", &err_so);
            }
            assert_eq!(
                super::eval_izel_source_with_izelc("forge main() {}").unwrap_err(),
                "out_err"
            );
            unsafe {
                match orig_pm_izelc {
                    Some(v) => std::env::set_var("IZEL_PM_IZELC", v),
                    None => std::env::remove_var("IZEL_PM_IZELC"),
                }
            }
            let _ = fs::remove_dir_all(&eval_dir);
        }

        // L850: run_external spawn failure
        assert!(super::run_external("__izel_no_such_bin_w11d__", &[]).is_err());

        // L873, L917, L1307, L1333: current_dir failpoints
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        let _ = super::detect_project_layout();
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        assert!(super::resolve_izel_entry_source().is_err());
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        assert!(super::lock_izel_project(false).is_err());
        super::FORCE_PM_CWD_FAIL.with(|c| c.set(true));
        assert!(super::verify_izel_project().is_err());

        let base = temp_project_root("w11d_pm");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // L820: create_project Lib write failure on read-only src/
        #[cfg(unix)]
        {
            let ro_proj = base.join("ro_lib");
            fs::create_dir_all(ro_proj.join("src")).unwrap();
            fs::set_permissions(ro_proj.join("src"), fs::Permissions::from_mode(0o555)).unwrap();
            assert!(create_project(ro_proj.to_str().unwrap(), NewProjectKind::Lib).is_err());
            let _ = fs::set_permissions(ro_proj.join("src"), fs::Permissions::from_mode(0o755));
        }

        // Izel project directory for Izel-layout error edges
        let iz_dir = base.join("iz_proj");
        fs::create_dir_all(iz_dir.join("src")).unwrap();
        fs::write(
            iz_dir.join("Izel.toml"),
            "[package]\nname = \"iz_proj\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::env::set_current_dir(&iz_dir).unwrap();

        // L1280 & L1344: missing entry source (no src/main.iz yet)
        assert!(super::run_izel_with_args(&["a".to_string()]).is_err());
        assert!(super::check_izel_project(false).is_err());

        // L1309: lock_izel_project(true) fails when Izel.lock missing
        assert!(super::lock_izel_project(true).is_err());

        // L1322: lock_izel_project(false) fs::write fails when Izel.lock is a directory
        fs::create_dir_all(iz_dir.join("Izel.lock")).unwrap();
        assert!(super::lock_izel_project(false).is_err());
        let _ = fs::remove_dir_all(iz_dir.join("Izel.lock"));

        // L1316: lock_izel_project(false) generate_lockfile fails on bad manifest
        fs::write(iz_dir.join("Izel.toml"), "[package]\nbad_no_eq\n").unwrap();
        assert!(super::lock_izel_project(false).is_err());
        // Restore valid Izel.toml and create src/main.iz
        fs::write(
            iz_dir.join("Izel.toml"),
            "[package]\nname = \"iz_proj\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(iz_dir.join("src/main.iz"), "forge main() {}\n").unwrap();

        // L1053: build_izel_project with incremental=true && run_after_build=true (dry-run)
        unsafe {
            std::env::set_var("IZEL_PM_DRY_RUN", "1");
        }
        assert!(super::build_izel_project(false, None, true, true).is_ok());

        // Now unset dry-run and set nonexistent IZELC_BIN so run_izelc fails deterministically
        unsafe {
            std::env::remove_var("IZEL_PM_DRY_RUN");
            std::env::set_var("IZELC_BIN", "/nonexistent_izelc_w11d");
            std::env::set_var("PATH", "");
        }
        // L1292, L1368, L1406: failing run_izelc in run_izel_with_args, test, bench
        assert!(super::run_izel_with_args(&["arg1".to_string()]).is_err());
        assert!(super::test_izel_project(None, None).is_err());
        assert!(super::bench_izel_project(None, None, None, false).is_err());

        // L1520, L1544, L1560, L1580: execute_command Izel layout errors
        assert!(super::execute_command(Command::Build {
            release: false,
            target: None,
            locked: true,
            frozen: false,
            incremental: false,
        })
        .is_err());
        assert!(super::execute_command(Command::Run { args: vec![] }).is_err());
        assert!(super::execute_command(Command::Test {
            filter: None,
            threads: None,
        })
        .is_err());
        assert!(super::execute_command(Command::Bench {
            filter: None,
            iters: None,
            warmup: None,
            json: false,
        })
        .is_err());

        // L1447: doc_izel_project parse_ast_from_file error (unreadable .iz file)
        #[cfg(unix)]
        {
            let bad_iz = iz_dir.join("src/unreadable.iz");
            fs::write(&bad_iz, "forge x() {}\n").unwrap();
            fs::set_permissions(&bad_iz, fs::Permissions::from_mode(0o000)).unwrap();
            assert!(super::doc_izel_project().is_err());
            let _ = fs::set_permissions(&bad_iz, fs::Permissions::from_mode(0o644));
            let _ = fs::remove_file(&bad_iz);
        }

        // Cargo layout directory for all run_cargo()? Err edges in execute_command
        let cg_dir = base.join("cg_proj");
        fs::create_dir_all(&cg_dir).unwrap();
        fs::write(
            cg_dir.join("Cargo.toml"),
            "[package]\nname = \"cg\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::env::set_current_dir(&cg_dir).unwrap();

        // L1540, L1568, L1584, L1617, L1640, L1650, L1663, L1668, L1676, L1682
        assert!(super::execute_command(Command::Run { args: vec![] }).is_err());
        assert!(super::execute_command(Command::Test {
            filter: None,
            threads: None,
        })
        .is_err());
        assert!(super::execute_command(Command::Bench {
            filter: None,
            iters: None,
            warmup: None,
            json: false,
        })
        .is_err());
        assert!(super::execute_command(Command::Fmt { check: true }).is_err());
        assert!(super::execute_command(Command::Lint).is_err());
        assert!(super::execute_command(Command::Doc { open: false }).is_err());
        assert!(super::execute_command(Command::Update).is_err());
        assert!(super::execute_command(Command::Publish).is_err());
        assert!(super::execute_command(Command::Clean).is_err());
        assert!(super::execute_command(Command::Tree).is_err());

        // Restore env and cwd
        std::env::set_current_dir(&orig_dir).unwrap();
        unsafe {
            match orig_dry {
                Some(v) => std::env::set_var("IZEL_PM_DRY_RUN", v),
                None => std::env::remove_var("IZEL_PM_DRY_RUN"),
            }
            match orig_path {
                Some(v) => std::env::set_var("PATH", v),
                None => std::env::remove_var("PATH"),
            }
            match orig_izelc {
                Some(v) => std::env::set_var("IZELC_BIN", v),
                None => std::env::remove_var("IZELC_BIN"),
            }
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v033_dep_paths_tree_and_audit() {
        let root = std::env::temp_dir().join(format!(
            "izel_v033_pm_unit_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("dep_a/src")).unwrap();
        std::fs::write(
            root.join("dep_a/Izel.toml"),
            "[package]\nname = \"dep_a\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("dep_a/src/lib.iz"),
            "open forge f() -> int { give 1 }\n",
        )
        .unwrap();

        // Missing manifest paths
        assert!(super::collect_izel_dep_paths(&root).is_none());
        assert!(super::tree_izel_project(&root).is_err());
        assert!(super::audit_izel_project(&root).is_err());

        // Manifest without path deps
        std::fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nreg = \"1.0.0\"\n",
        )
        .unwrap();
        assert!(super::collect_izel_dep_paths(&root).is_none());
        assert!(super::tree_izel_project(&root).is_ok());
        assert!(super::audit_izel_project(&root).is_ok());

        // Manifest with path + git + registry deps and unpinned audit findings
        std::fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ndep_a = { path = \"dep_a\" }\nwild = \"*\"\nrepo = { git = \"https://example.com/r.git\" }\nreg = \"1.2.3\"\n",
        )
        .unwrap();
        let dep_paths = super::collect_izel_dep_paths(&root).expect("path dep expected");
        assert!(dep_paths.contains("dep_a="));
        assert!(super::tree_izel_project(&root).is_ok());
        let err = super::audit_izel_project(&root).unwrap_err();
        assert!(err.contains("wildcard") && err.contains("without rev"));

        // Clean manifest with pinned git rev + Izel.lock (covers g.rev.is_some() branch)
        std::fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ndep_a = { path = \"dep_a\" }\npinned = { git = \"https://example.com/r.git\", rev = \"deadbeefcafe\" }\n",
        )
        .unwrap();
        let lock = izel_pm::lockfile::generate_lockfile(&root, None).unwrap();
        std::fs::write(
            root.join("Izel.lock"),
            izel_pm::lockfile::render_lockfile(&lock),
        )
        .unwrap();
        assert!(super::audit_izel_project(&root).is_ok());

        // Tampered Izel.lock triggers verify_project_lockfile error path
        std::fs::write(root.join("Izel.lock"), "corrupted = true\n").unwrap();
        assert!(super::audit_izel_project(&root).is_err());

        // Invalid Izel.toml covers parse_manifest error paths in collect/tree/audit + execute_command
        std::fs::write(root.join("Izel.toml"), "[package\nname = \"broken\"\n").unwrap();
        assert!(super::collect_izel_dep_paths(&root).is_none());
        assert!(super::tree_izel_project(&root).is_err());
        assert!(super::audit_izel_project(&root).is_err());
        {
            let _guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let prev = std::env::current_dir().unwrap();
            std::env::set_current_dir(&root).unwrap();
            let tree_err = super::execute_command(super::Command::Tree);
            let audit_err = super::execute_command(super::Command::Audit);
            std::env::set_current_dir(&prev).unwrap();
            assert!(tree_err.is_err());
            assert!(audit_err.is_err());
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_v036_transitive_deps_cycle_tree_and_advisory_audit() {
        let uniq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("izel_v036_pm_{}", uniq));
        let dep_a = root.join("dep_a");
        let dep_b = root.join("dep_b");
        let cached_git = root.join(".izel").join("git").join("gitpkg");
        std::fs::create_dir_all(&dep_a).unwrap();
        std::fs::create_dir_all(&dep_b).unwrap();
        std::fs::create_dir_all(&cached_git).unwrap();

        // root -> dep_a -> dep_b -> dep_a (cycle!) + cached gitpkg + badpkg 0.1.0
        std::fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"root\"\nversion = \"0.1.0\"\n[dependencies]\ndep_a = { path = \"dep_a\" }\ngitpkg = { git = \"https://example.com/gitpkg.git\", rev = \"abc123def4564\" }\nbadpkg = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dep_a.join("Izel.toml"),
            "[package]\nname = \"dep_a\"\nversion = \"0.1.0\"\n[dependencies]\ndep_b = { path = \"../dep_b\" }\nmissing_sub = { path = \"../missing_sub\" }\n",
        )
        .unwrap();
        std::fs::write(
            dep_b.join("Izel.toml"),
            "[package]\nname = \"dep_b\"\nversion = \"0.1.0\"\n[dependencies]\ndep_a = { path = \"../dep_a\" }\n",
        )
        .unwrap();
        // Invalid Izel.toml inside cached_git exercises parse error skip in recursive collector
        std::fs::write(cached_git.join("Izel.toml"), "[broken").unwrap();

        let paths = super::collect_izel_dep_paths(&root).unwrap();
        assert!(paths.contains("dep_a="));
        assert!(paths.contains("dep_b="));
        assert!(paths.contains("gitpkg="));
        assert!(super::tree_izel_project(&root).is_ok());

        // Exercise invalid manifest in nested dir for render_dep_tree_recursive
        std::fs::write(dep_b.join("Izel.toml"), "[broken").unwrap();
        assert!(super::tree_izel_project(&root).is_ok());

        // Structured advisory database check
        std::fs::write(
            root.join("izel-advisories.toml"),
            "# comment\n\nmalformed_line\notherpkg | 1.0.0 | IZEL-SA-0000 | unrelated\nbadpkg | 9.9.9 | IZEL-SA-9999 | non-matching version\nbadpkg | 0.1.0 | IZEL-SA-2026-0001 | test advisory\ngitpkg | * | IZEL-SA-2026-0002 | wildcard advisory\n",
        )
        .unwrap();
        let err = super::audit_izel_project(&root).unwrap_err();
        assert!(err.contains("IZEL-SA-2026-0001"));
        assert!(err.contains("IZEL-SA-2026-0002"));

        // Verify real TOML [[advisory]] format and canonical .izel-cache git checkout path
        std::fs::write(
            root.join("izel-advisories.toml"),
            "[[advisory]]\npackage = \"badpkg\"\nversion = \"0.1.0\"\n[[advisory]]\npackage = \"badpkg\"\nversion = \"9.9.9\"\nid = \"IZEL-SA-2026-0098\"\nsummary = \"wrong ver\"\n[[advisory]]\npackage = \"badpkg\"\nversion = \"0.1.0\"\nid = \"IZEL-SA-2026-0099\"\nsummary = \"toml advisory\"\nother = \"ignored\"\n[[advisory]]\npackage = \"gitpkg\"\nversion = \"*\"\nid = \"IZEL-SA-2026-0100\"\nsummary = \"wildcard toml\"\ngitpkg | rev=abc123def4564 | IZEL-SA-2026-0101 | pipe with equals\n",
        )
        .unwrap();
        let toml_err = super::audit_izel_project(&root).unwrap_err();
        assert!(toml_err.contains("IZEL-SA-2026-0099"));
        assert!(toml_err.contains("IZEL-SA-2026-0100"));

        let spec = izel_pm::manifest::GitDepSpec {
            url: "https://example.com/gitpkg.git".into(),
            branch: None,
            tag: None,
            rev: Some("abc123def4564".into()),
        };
        // Also test TOML summary containing a '|' character
        std::fs::write(
            root.join("izel-advisories.toml"),
            "[[advisory]]\npackage = \"badpkg\"\nversion = \"0.1.0\"\nid = \"IZEL-SA-2026-0099\"\nsummary = \"XSS | CSRF\"\n",
        )
        .unwrap();
        let pipe_summary_err = super::audit_izel_project(&root).unwrap_err();
        assert!(pipe_summary_err.contains("XSS | CSRF"));

        // Verify TOML string unquoting, escape decoding, section isolation, prerelease ordering, and semver ranges
        assert_eq!(
            super::parse_toml_string_value(r#""a\"b\nc\rd\te\bf\f""#).unwrap(),
            "a\"b\nc\rd\te\x08f\x0c"
        );
        assert!(super::parse_toml_string_value(r#""unterminated\"#).is_err());
        assert_eq!(
            super::parse_toml_string_value("'lit' # cmt").unwrap(),
            "lit"
        );
        assert_eq!(
            super::parse_toml_string_value("bare # cmt").unwrap(),
            "bare"
        );
        assert_eq!(super::parse_semver_version("1.2.3.4"), None);
        assert_eq!(super::parse_semver_version("1.bad"), None);
        assert_eq!(super::parse_semver_version("1.2.bad"), None);
        assert!(!super::advisory_version_matches("", "1.0.0"));
        assert!(!super::advisory_version_matches("<2.0.0", "not-a-ver"));
        assert!(super::advisory_version_matches(">=1.0.0, <2.0.0", "1.2.3"));
        assert!(super::advisory_version_matches("<=1.2.3, >1.0.0", "1.2.3"));
        assert!(super::advisory_version_matches("<1.0.0", "1.0.0-alpha"));
        assert!(!super::advisory_version_matches("<1.0.0-alpha", "1.0.0"));
        assert!(super::advisory_version_matches(
            "<1.0.0-beta",
            "1.0.0-alpha"
        ));
        assert!(super::advisory_version_matches("<2.0.0", "^1.2.0"));
        assert!(super::advisory_version_matches("^1.2.0", "1.9.0"));
        assert!(!super::advisory_version_matches("^1.2.0", "1.1.0"));
        assert!(super::advisory_version_matches("^0.2.0", "0.2.5"));
        assert!(super::advisory_version_matches("^0.0.3", "0.0.3"));
        assert!(super::advisory_version_matches("~1.2.0", "1.2.9"));
        assert!(!super::advisory_version_matches("~1.2.0", "1.1.0"));
        assert!(!super::advisory_version_matches("~1.2.0", "1.3.0"));
        assert!(super::advisory_version_matches("1.2.3", "1.2.3"));
        assert!(!super::advisory_version_matches("^1.2.0", "2.0.0"));
        assert!(!super::advisory_version_matches("^1.2.0", "2.0.0-alpha"));
        assert!(!super::advisory_version_matches("~1.2.0", "1.3.0-alpha"));
        assert!(super::advisory_version_matches(
            "<1.0.0-alpha.10",
            "1.0.0-alpha.2"
        ));
        assert!(!super::advisory_version_matches(
            "<1.0.0-alpha.2",
            "1.0.0-alpha.10"
        ));
        assert!(super::advisory_version_matches("<1.0.0-alpha", "1.0.0-1"));
        assert!(!super::advisory_version_matches("<1.0.0-1", "1.0.0-alpha"));
        assert!(super::advisory_version_matches(
            "<1.0.0-alpha.1",
            "1.0.0-alpha"
        ));
        assert!(!super::advisory_version_matches(
            "<1.0.0-alpha",
            "1.0.0-alpha.1"
        ));
        assert!(super::advisory_version_matches(
            "=1.0.0-alpha.1",
            "1.0.0-alpha.1"
        ));
        assert!(super::advisory_version_matches(
            ">=1.4.0, <2.0.0",
            ">=1.0.0, <=1.5.0"
        ));
        assert!(!super::advisory_version_matches(
            ">=2.0.0",
            ">=1.0.0, <2.0.0"
        ));
        assert!(super::advisory_version_matches("<2.0.0", ">1.0.0, <1.9.0"));
        assert!(super::advisory_version_matches(
            ">=1.5.0, <2.0.0",
            ">=1.0.0, <2.0.0"
        ));
        assert!(!super::advisory_version_matches("=1.0.0", ">1.0.0, <1.9.0"));
        assert!(!super::advisory_version_matches("=1.9.0", ">1.0.0, <1.9.0"));
        assert!(super::advisory_version_matches("=1.5.0", ">1.0.0, <1.9.0"));
        assert!(!super::advisory_version_matches("=1.0.0", "1.0.0-"));
        assert!(!super::advisory_version_matches("=1.0.0", "vv1.0.0"));
        assert!(super::advisory_version_matches("<2.0.0", ">1.0.0"));
        assert!(!super::advisory_version_matches("<1.0.0", ">1.0.0"));
        assert!(super::advisory_version_matches("<=1.0.0", ">=1.0.0"));
        assert!(!super::advisory_version_matches("<1.0.0", ">=1.0.0"));
        assert!(!super::advisory_version_matches("<=1.0.0", ">1.0.0"));
        assert!(super::advisory_version_matches(
            ">1.0.0, <=2.0.0",
            ">=1.5.0, <2.0.0"
        ));
        assert!(super::advisory_version_matches(
            ">=1.0.0, <2.0.0",
            ">1.0.0, <=2.0.0"
        ));
        assert!(super::advisory_version_matches(
            ">1.0.0, <2.0.0",
            ">1.2.0, <1.8.0"
        ));
        assert!(super::advisory_version_matches(
            ">1.2.0, <1.8.0",
            ">1.0.0, <2.0.0"
        ));
        assert!(super::advisory_version_matches("*", "1.2.3"));
        assert!(super::advisory_version_matches("1.2.3", "*"));
        assert!(super::advisory_version_matches("^0.0.1", "0.0.1"));
        assert!(!super::advisory_version_matches("^0.0.1", "0.0.2-alpha"));

        std::fs::write(
            root.join("izel-advisories.toml"),
            "[[advisory]] # inline header comment\npackage = 'badpkg' # inline\nversion = \">=0.1.0, <1.0.0\"\nid = \"IZEL-2026-0010\"\nsummary = \"range \\\"hit\\\"\"\nunknown = \"ignored\"\n[unclosed_line\n[other]\npackage = \"badpkg\"\nversion = \"*\"\nid = \"SHOULD-NOT-BLEED\"\n",
        )
        .unwrap();
        let semver_err = super::audit_izel_project(&root).unwrap_err();
        assert!(semver_err.contains("IZEL-2026-0010"));
        assert!(!semver_err.contains("SHOULD-NOT-BLEED"));
        // Restore IZEL-SA-2026-0099 for subsequent cycle assertion
        std::fs::write(
            root.join("izel-advisories.toml"),
            "[[advisory]]\npackage = \"badpkg\"\nversion = \"0.1.0\"\nid = \"IZEL-SA-2026-0099\"\nsummary = \"XSS | CSRF\"\n",
        )
        .unwrap();

        let canon_git =
            izel_pm::resolve::git_cache_checkout_dir(&root.join(".izel-cache"), "gitpkg", &spec);
        std::fs::create_dir_all(&canon_git).unwrap();
        let paths_canon = super::collect_izel_dep_paths(&root).unwrap();
        assert!(paths_canon.contains(&canon_git.display().to_string()));
        // Cached git dir without Izel.toml exercises the false branch of is_file()
        let _ = super::audit_izel_project(&root);

        // Cached git dependency with invalid transitive Izel.toml -> reported by audit_deps_recursive
        std::fs::write(canon_git.join("Izel.toml"), "not valid toml = = =").unwrap();
        let bad_git_err = super::audit_izel_project(&root).unwrap_err();
        assert!(bad_git_err.contains("invalid transitive manifest 'gitpkg'"));

        // Cached git dependency with valid transitive Izel.toml containing a wildcard dep
        std::fs::write(
            canon_git.join("Izel.toml"),
            "[package]\nname = \"gitpkg\"\nversion = \"0.1.0\"\n[dependencies]\nwild_trans = \"*\"\n",
        )
        .unwrap();
        let valid_git_err = super::audit_izel_project(&root).unwrap_err();
        assert!(valid_git_err.contains("unpinned wildcard version for 'wild_trans'"));

        // Restore valid dep_b with cycle back to dep_a to cover audit_deps_recursive cycle skip
        std::fs::write(
            dep_b.join("Izel.toml"),
            "[package]\nname = \"dep_b\"\nversion = \"0.1.0\"\n[dependencies]\ndep_a = { path = \"../dep_a\" }\n",
        )
        .unwrap();
        let cycle_err = super::audit_izel_project(&root).unwrap_err();
        assert!(cycle_err.contains("IZEL-SA-2026-0099"));

        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn v043_semver_interval_edges_and_locked_audit() {
        assert!(crate::advisory_version_matches(
            ">2.0.0, >=1.0.0",
            ">=2.5.0"
        ));
        assert!(crate::advisory_version_matches(">=1.0.0", ">=2.0.0"));
        assert!(crate::advisory_version_matches("<=2.0.0", "<=1.0.0"));
        assert!(!crate::advisory_version_matches("<=bad", "1.0.0"));
        assert!(!crate::advisory_version_matches(">=bad", "1.0.0"));
        assert!(!crate::advisory_version_matches("<bad", "1.0.0"));
        assert!(!crate::advisory_version_matches(">bad", "1.0.0"));
        assert!(!crate::advisory_version_matches("^bad", "1.0.0"));
        assert!(!crate::advisory_version_matches("~bad", "1.0.0"));

        let root =
            std::env::temp_dir().join(format!("izel_pm_v043_lock_audit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".izel-cache/registry/foo/1.2.3")).unwrap();
        fs::write(
            root.join(".izel-cache/registry/foo/1.2.3/lib.iz"),
            "forge ok() -> i32 { give 0 }",
        )
        .unwrap();
        fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"lock_audit\"\nversion = \"0.1.0\"\n[dependencies]\nfoo = \"^1.0.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("izel-advisories.toml"),
            "foo | <1.3.0 | IZEL-ADV-LOCK | locked version vulnerable\n",
        )
        .unwrap();
        let lock =
            izel_pm::lockfile::generate_lockfile(&root, Some(&root.join(".izel-cache"))).unwrap();
        fs::write(
            root.join("Izel.lock"),
            izel_pm::lockfile::render_lockfile(&lock),
        )
        .unwrap();
        let lock_err = crate::audit_izel_project(&root).unwrap_err();
        assert!(lock_err.contains("IZEL-ADV-LOCK"), "got: {}", lock_err);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn semver_rejects_empty_build_empty_pre_and_leading_zero_pre() {
        assert!(crate::parse_semver_version("10.20.30").is_some());
        assert!(crate::parse_semver_version("1.0.0+").is_none());
        assert!(crate::parse_semver_version("1.0.0-alpha..beta").is_none());
        assert!(crate::parse_semver_version("1.0.0-alpha.").is_none());
        assert!(crate::parse_semver_version("1.0.0-01").is_none());
        assert!(crate::parse_semver_version("1.0.0-0").is_some());
        assert!(crate::parse_semver_version("1.0.0+build.").is_none());
        assert!(crate::parse_semver_version("1.0.0+bad/chars").is_none());
        assert!(crate::parse_semver_version("1.0.0-alpha_1").is_none());
        assert!(crate::parse_semver_version("01.0.0").is_none());
        assert!(crate::parse_semver_version("+1.0.0").is_none());
        assert!(crate::parse_semver_version("1.0.0-alpha.1+build.1").is_some());
    }

    #[test]
    fn audit_checks_duplicate_and_unwalked_lockfile_entries() {
        let root = std::env::temp_dir().join(format!(
            "izel_pm_audit_dup_lock_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"dup_lock\"\nversion = \"0.1.0\"\n[dependencies]\n",
        )
        .unwrap();
        fs::write(
            root.join("izel-advisories.toml"),
            "phantom | <2.0.0 | IZEL-ADV-PHANTOM | unwalked lockfile vuln
",
        )
        .unwrap();
        let mut lock = izel_pm::lockfile::generate_lockfile(&root, None).unwrap();
        lock.packages.push(izel_pm::lockfile::LockedPackage {
            name: "phantom".to_string(),
            version: "1.0.0".to_string(),
            source: Some("registry+default".to_string()),
            checksum: Some(
                "sha256:836e518aae9354797cb5015960b9857b48db05370d5e3907f568f01c9472a6a4"
                    .to_string(),
            ),
        });
        fs::write(
            root.join("Izel.lock"),
            izel_pm::lockfile::render_lockfile(&lock),
        )
        .unwrap();
        let err = crate::audit_izel_project(&root).unwrap_err();
        assert!(err.contains("extraneous package 'phantom'"), "got: {err}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn audit_propagates_unreadable_and_malformed_lockfile_errors() {
        let dir =
            std::env::temp_dir().join(format!("izel_pm_audit_lock_err_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        // Malformed Izel.lock must propagate parse error.
        fs::write(dir.join("Izel.lock"), "version = not_a_number\n").unwrap();
        let bad_ver = super::audit_izel_project(&dir).unwrap_err();
        assert!(!bad_ver.is_empty());

        // Lockfile failing verification must also propagate error.
        fs::write(dir.join("Izel.lock"), "[[package]]\nname = \"broken\"\n").unwrap();
        let bad_parse = super::audit_izel_project(&dir).unwrap_err();
        assert!(!bad_parse.is_empty());

        // Unreadable Izel.lock (directory) must propagate read error.
        fs::remove_file(dir.join("Izel.lock")).unwrap();
        fs::create_dir(dir.join("Izel.lock")).unwrap();
        let bad_read = super::audit_izel_project(&dir).unwrap_err();
        assert!(bad_read.contains("failed to read"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn semver_big_numeric_prerelease_space_ranges_and_unreadable_advisories() {
        // Numeric prerelease identifiers > u64::MAX must sort numerically, not lexicographically.
        let big_a = crate::parse_semver_version("1.0.0-99999999999999999999").unwrap();
        let big_b = crate::parse_semver_version("1.0.0-100000000000000000000").unwrap();
        let alpha = crate::parse_semver_version("1.0.0-alpha").unwrap();
        assert_eq!(crate::cmp_semver(&big_a, &big_b), std::cmp::Ordering::Less);
        assert_eq!(crate::cmp_semver(&big_b, &alpha), std::cmp::Ordering::Less);

        // Space-separated compound ranges (with or without operator whitespace).
        assert!(crate::advisory_version_matches(">=1.0.0 <2.0.0", "1.5.0"));
        assert!(crate::advisory_version_matches(">= 1.0.0 < 2.0.0", "1.5.0"));
        assert!(!crate::advisory_version_matches(">=1.0.0 <2.0.0", "2.0.0"));
        assert!(crate::parse_semver_interval(" , ").is_none());
        assert!(crate::parse_semver_interval(">=").is_none());

        // Unreadable izel-advisories.toml (directory) must propagate read error.
        let dir = std::env::temp_dir().join(format!("izel_pm_adv_err_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::create_dir(dir.join("izel-advisories.toml")).unwrap();
        let err = super::audit_izel_project(&dir).unwrap_err();
        assert!(err.contains("failed to read"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_numeric_ident_and_broken_advisory_symlink() {
        assert!(!crate::is_numeric_ident(""));
        assert!(crate::is_numeric_ident("42"));
        #[cfg(unix)]
        {
            let dir = std::env::temp_dir().join(format!("izel_pm_symlink_{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("Izel.toml"),
                "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
            )
            .unwrap();
            std::os::unix::fs::symlink(
                dir.join("missing-target.toml"),
                dir.join("izel-advisories.toml"),
            )
            .unwrap();
            let err = super::audit_izel_project(&dir).unwrap_err();
            assert!(err.contains("failed to read"));
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[cfg(unix)]
    #[test]
    fn audit_rejects_broken_symlink_lockfile() {
        let dir =
            std::env::temp_dir().join(format!("izel_audit_broken_lock_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(dir.join("missing.lock"), dir.join("Izel.lock")).unwrap();
        let err = super::audit_izel_project(&dir).unwrap_err();
        assert!(err.contains("failed to read"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn test_v0500_audit_path_escape_and_symlink_cache() {
        let dir = std::env::temp_dir().join(format!("izel_audit_v0500_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let real_cache = dir.join("real_cache");
        fs::create_dir_all(&real_cache).unwrap();
        std::os::unix::fs::symlink(&real_cache, dir.join(".izel-cache")).unwrap();
        assert!(super::project_cache_dir(&dir).is_none());

        let valid_sub = dir.join("sub_ok");
        let bad_sub = dir.join("sub_bad");
        let empty_sub = dir.join("sub_empty");
        fs::create_dir_all(&valid_sub).unwrap();
        fs::create_dir_all(&bad_sub).unwrap();
        fs::create_dir_all(&empty_sub).unwrap();
        fs::write(
            valid_sub.join("Izel.toml"),
            "[package]\nname = \"sub_ok\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(bad_sub.join("Izel.toml"), "not valid toml [[\n").unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nesc = { path = \"../outside\" }\nabs = { path = \"/etc\" }\na = { path = \"sub_ok\" }\nb = { path = \"sub_ok\" }\nbad = { path = \"sub_bad\" }\nempty = { path = \"sub_empty\" }\nmissing = { path = \"does_not_exist\" }\n",
        )
        .unwrap();
        let err = super::audit_izel_project(&dir).unwrap_err();
        assert!(err.contains("escapes project directory"), "got: {err}");
        assert!(err.contains("invalid transitive manifest"), "got: {err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_v0510_audit_skips_symlink_intermediate_path_component() {
        let dir =
            std::env::temp_dir().join(format!("izel_pm_v0510_sym_mid_{}", std::process::id()));
        let outside =
            std::env::temp_dir().join(format!("izel_pm_v0510_outside_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(outside.join("nested")).unwrap();
        fs::write(outside.join("nested").join("Izel.toml"), "invalid [[\n").unwrap();
        fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("linkdir")).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nesc = { path = \"linkdir/nested\" }\n",
        )
        .unwrap();
        // Because `linkdir` is a symlink component, audit must NOT traverse into `outside/nested/Izel.toml`
        let res = super::audit_izel_project(&dir);
        let err = res.unwrap_err().to_string();
        assert!(
            err.contains("unsafe symlink in path dependency"),
            "symlink intermediate dir should fail audit with finding, got: {err}"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn test_v0530_audit_invalid_and_missing_path_dep_and_bad_segments() {
        let base = std::env::temp_dir().join(format!(
            "izel_pm_v0530_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nbad_tbl = \"{ foo = \'bar\' }\"\nmissing = { path = \"nope\" }\n",
        )
        .unwrap();
        let err = super::audit_izel_project(&base).unwrap_err();
        assert!(
            err.contains("invalid inline dependency 'bad_tbl'"),
            "got: {err}"
        );
        assert!(
            err.contains("missing path dependency 'missing'"),
            "got: {err}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v0570_parse_toml_string_value_quotes_comments_and_escapes() {
        assert_eq!(
            super::parse_toml_string_value(r#""a'b#c\\d" # trailing"#).unwrap(),
            r#"a'b#c\d"#
        );
        assert_eq!(
            super::parse_toml_string_value(r#"'single "quote" # kept' # comment"#).unwrap(),
            r#"single "quote" # kept"#
        );
        assert_eq!(
            super::parse_toml_string_value(r#"bare\xval # comment"#).unwrap(),
            r#"bare\xval"#
        );
        assert!(super::parse_toml_string_value(r#""bad\x""#).is_err());
    }

    #[test]
    fn test_v0580_advisory_malformed_field_emits_finding() {
        let mut findings = Vec::new();
        super::check_advisory_db_raw(
            Some("[[advisory]]\npackage = \"bad\\x\"\n"),
            "foo",
            "1.0.0",
            &mut findings,
        );
        assert!(findings
            .iter()
            .any(|f| f.contains("invalid advisory field 'package'")));
    }

    #[test]
    fn test_v0590_advisory_invalid_field_deduplicated() {
        let db = "[[advisory]]\npackage = \"a\"b\"\nversion = \"1.0.0\"\nid = \"IZ-1\"\nsummary = \"bad\"\n";
        let mut findings = Vec::new();
        super::check_advisory_db_raw(Some(db), "dep1", "1.0.0", &mut findings);
        super::check_advisory_db_raw(Some(db), "dep2", "1.0.0", &mut findings);
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn test_v0590_audit_fails_on_valid_lockfile_checksum_mismatch() {
        let dir = std::env::temp_dir().join(format!(
            "izel_v0590_audit_lock_mismatch_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\n",
        )
        .unwrap();
        fs::write(dir.join("src/main.iz"), "fn main() -> Int { 0 }\n").unwrap();
        // Valid lockfile syntax (parse_lockfile succeeds), but contains a stale/bogus package
        // so verify_project_lockfile_with_content returns Err at line 1623.
        fs::write(
            dir.join("Izel.lock"),
            "version = 1\n\n[[package]]\nname = \"ghost\"\nversion = \"1.0.0\"\nchecksum = \"sha256:0000\"\n",
        )
        .unwrap();
        let err = super::audit_izel_project(&dir).unwrap_err();
        assert!(!err.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0600_advisory_toml_isolation_and_dedup() {
        // Unknown [meta] section with pipe-delimited line must not leak into pipe parser.
        let db_meta = r#"[meta]
dep1 | 1.0.0 | IZ-99 | leaked
[[advisory]]
package = "dep1"
version = "1.0.0"
id = "IZ-1"
summary = "real"
[[advisory]]
package = "dep1"
version = "1.0.0"
id = "IZ-1"
summary = "real"
"#;
        let mut findings = Vec::new();
        super::check_advisory_db_raw(Some(db_meta), "dep1", "1.0.0", &mut findings);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].contains("IZ-1"));

        // Duplicate pipe-delimited advisory lines are also deduplicated.
        let db_pipe = "dep1 | 1.0.0 | IZ-2 | dup\ndep1 | 1.0.0 | IZ-2 | dup\n";
        let mut f2 = Vec::new();
        super::check_advisory_db_raw(Some(db_pipe), "dep1", "1.0.0", &mut f2);
        assert_eq!(f2.len(), 1);
    }

    #[test]
    fn test_v0890_create_repl_temp_file_retry_and_exhaustion() {
        let dir = std::env::temp_dir().join(format!("izel_v0890_repl_tmp_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // Pre-create seq 0 so attempt 0 hits AlreadyExists and retries to seq 1
        let existing0 = dir.join("izel_repl_99_12345_0.iz");
        fs::write(&existing0, b"occupied").unwrap();
        let mut seq = 0u64;
        let (path, _file) = super::create_repl_temp_file_in(
            &dir,
            99,
            12345,
            &mut || {
                let s = seq;
                seq += 1;
                s
            },
            4,
        )
        .unwrap();
        assert_eq!(path, dir.join("izel_repl_99_12345_1.iz"));
        // Exhaustion when all candidates already exist
        let mut seq2 = 0u64;
        let err = super::create_repl_temp_file_in(
            &dir,
            99,
            12345,
            &mut || {
                let s = seq2;
                seq2 += 1;
                s
            },
            2,
        )
        .unwrap_err();
        assert!(err.contains("exhausted repl temp file candidates"));
        // Non-AlreadyExists I/O error propagated through write_repl_temp_file_in
        let missing_dir = dir.join("does_not_exist");
        let err2 =
            super::write_repl_temp_file_in(&missing_dir, 99, 12345, &mut || 0, 1, "let x = 1;")
                .err()
                .expect("expected write_repl_temp_file_in error");
        assert!(err2.contains("failed to write repl temp file"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0900_repl_candidate_fallback_and_pipe_advisory_with_equals() {
        let dir = std::env::temp_dir().join(format!("izel_v0900_pm_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dummy_src = dir.join("sample.iz");
        fs::write(&dummy_src, b"").unwrap();
        let out = super::run_izelc_candidates_output(
            &[
                dir.join("definitely_missing_izelc_bin")
                    .to_string_lossy()
                    .to_string(),
                "/bin/true".to_string(),
            ],
            &dummy_src,
        )
        .unwrap();
        assert!(out.status.success());
        let err_nf = super::run_izelc_candidates_output(
            &[dir.join("missing_1").to_string_lossy().to_string()],
            &dummy_src,
        )
        .unwrap_err();
        assert!(err_nf.contains("executable not found"));
        let err_dir =
            super::run_izelc_candidates_output(&[dir.to_string_lossy().to_string()], &dummy_src)
                .unwrap_err();
        assert!(err_dir.contains("failed to run"));
        let mut findings = Vec::new();
        super::check_advisory_db_raw(
            Some("dep|1.0.0|IZEL-900|bad key=val parsing"),
            "dep",
            "1.0.0",
            &mut findings,
        );
        assert_eq!(findings.len(), 1);
        assert!(findings[0].contains("IZEL-900"));
        assert!(findings[0].contains("key=val"));
        let mut findings2 = Vec::new();
        super::check_advisory_db_raw(
            Some("[[advisory]]\npackage = \"dep\"\nversion = \"1.0.0\"\nid = \"IZEL-901\"\nsummary = \"ok\"\nmalformed_line_after_toml\n"),
            "dep",
            "1.0.0",
            &mut findings2,
        );
        assert_eq!(findings2.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v01090_parse_bin_path_edge_cases() {
        assert_eq!(
            crate::parse_bin_path_from_manifest(
                "[[ bin ]] # comment\npath_extra = \"bad.iz\"\npath = \"src/my#app.iz\"\n"
            ),
            Some("src/my#app.iz".to_string())
        );
        assert_eq!(
            crate::parse_bin_path_from_manifest("[[bin]]\npath = 'src/single.iz'\n"),
            Some("src/single.iz".to_string())
        );
        assert_eq!(
            crate::parse_bin_path_from_manifest("[[other]]\npath = \"nope.iz\"\n"),
            None
        );
        assert_eq!(
            crate::parse_bin_path_from_manifest("[[bin]]\npath = \"\"\npath = \"unterminated\n"),
            None
        );
    }

    #[test]
    fn test_v01120_create_project_and_tilde_major_semver() {
        assert!(create_project("bad\\name", NewProjectKind::Bin).is_err());
        assert!(create_project("bad#name", NewProjectKind::Bin).is_err());
        let iv = crate::parse_semver_interval("~1").expect("valid ~1");
        assert!(matches!(
            iv.max,
            super::Bound::Exclusive(ref p) if p.major == 2 && p.minor == 0
        ));
    }

    #[test]
    fn test_v01130_remove_dependency_bad_token_and_readonly_write_error() {
        let _guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(crate::remove_dependency_from_manifest("bad\"pkg").is_err());

        let orig = std::env::current_dir().unwrap();
        let tmp = std::env::temp_dir().join(format!("izel_v01130_rm_ro_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let manifest = tmp.join("Izel.toml");
        std::fs::write(
            &manifest,
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = \"1.0\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o444)).unwrap();
            std::env::set_current_dir(&tmp).unwrap();
            let missing = crate::remove_dependency_from_manifest("nonexistent_dep");
            assert!(missing.unwrap_err().contains("not found"));
            let res = crate::remove_dependency_from_manifest("foo");
            std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(res.is_err());
            assert!(res.unwrap_err().contains("failed to write"));
            // Writable manifest succeeds
            assert!(crate::remove_dependency_from_manifest("foo").is_ok());
            // Missing manifest triggers failed to read
            std::fs::remove_file(&manifest).unwrap();
            let rd_err = crate::remove_dependency_from_manifest("foo");
            std::env::set_current_dir(&orig).unwrap();
            assert!(rd_err.unwrap_err().contains("failed to read"));
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v01140_init_command_parsing_and_execution() {
        use super::{execute_command, init_project_in_dir};
        use std::env;
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_command(&s(&["init"])).unwrap(),
            Command::Init {
                kind: NewProjectKind::Bin
            }
        );
        assert_eq!(
            parse_command(&s(&["init", "--bin"])).unwrap(),
            Command::Init {
                kind: NewProjectKind::Bin
            }
        );
        assert_eq!(
            parse_command(&s(&["init", "--lib"])).unwrap(),
            Command::Init {
                kind: NewProjectKind::Lib
            }
        );
        assert_eq!(
            parse_command(&s(&["init", "--workspace"])).unwrap(),
            Command::Init {
                kind: NewProjectKind::Workspace
            }
        );
        assert!(parse_command(&s(&["init", "--bogus"])).is_err());
        assert!(parse_command(&s(&["init", "--bin", "--lib"])).is_err());

        let base = std::env::temp_dir().join(format!("izel_init_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);

        // Bin init (with pre-existing src/main.iz skipped and fresh)
        let d_bin = base.join("my_bin_app");
        fs::create_dir_all(&d_bin).unwrap();
        init_project_in_dir(&d_bin, NewProjectKind::Bin).unwrap();
        assert!(d_bin.join("Izel.toml").exists());
        assert!(d_bin.join("src/main.iz").exists());
        // AlreadyExists error path
        assert!(init_project_in_dir(&d_bin, NewProjectKind::Bin).is_err());

        // Bin init when src/main.iz already exists (Izel.toml absent)
        let d_bin2 = base.join("my_bin_existing");
        fs::create_dir_all(d_bin2.join("src")).unwrap();
        fs::write(d_bin2.join("src/main.iz"), "// custom").unwrap();
        init_project_in_dir(&d_bin2, NewProjectKind::Bin).unwrap();
        assert_eq!(
            fs::read_to_string(d_bin2.join("src/main.iz")).unwrap(),
            "// custom"
        );

        // Lib init (fresh + existing src/lib.iz)
        let d_lib = base.join("my_lib");
        fs::create_dir_all(&d_lib).unwrap();
        init_project_in_dir(&d_lib, NewProjectKind::Lib).unwrap();
        assert!(d_lib.join("src/lib.iz").exists());

        let d_lib2 = base.join("my_lib_existing");
        fs::create_dir_all(d_lib2.join("src")).unwrap();
        fs::write(d_lib2.join("src/lib.iz"), "// custom lib").unwrap();
        init_project_in_dir(&d_lib2, NewProjectKind::Lib).unwrap();
        assert_eq!(
            fs::read_to_string(d_lib2.join("src/lib.iz")).unwrap(),
            "// custom lib"
        );

        // Workspace init + execute_command(Command::Init) via CWD_LOCK
        let d_ws = base.join("my_ws");
        fs::create_dir_all(&d_ws).unwrap();
        let _guard = CWD_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let orig = env::current_dir().unwrap();
        env::set_current_dir(&d_ws).unwrap();
        assert!(execute_command(Command::Init {
            kind: NewProjectKind::Workspace
        })
        .is_ok());
        assert!(execute_command(Command::Init {
            kind: NewProjectKind::Workspace
        })
        .is_err());
        env::set_current_dir(&orig).unwrap();

        // Fix Wave #4: Izel layout Update (writes Izel.lock) / Publish (validates metadata+lockfile) / Test --threads
        let d_iz = base.join("iz_app_fw4");
        fs::create_dir_all(d_iz.join("src")).unwrap();
        fs::write(
            d_iz.join("Izel.toml"),
            "[package]\nname = \"iz_app_fw4\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        fs::write(d_iz.join("src/main.iz"), "forge main() -> int { give 0 }\n").unwrap();
        env::set_current_dir(&d_iz).unwrap();
        assert!(execute_command(Command::Update).is_ok());
        assert!(
            d_iz.join("Izel.lock").is_file(),
            "izel update must write Izel.lock"
        );
        assert!(execute_command(Command::Publish).is_ok());

        // Single-file test_izel_project with threads=Some(2) hits files.len() <= 1 branch
        let fake_ok = d_iz.join("fake_izelc_ok.sh");
        let fake_err = d_iz.join("fake_izelc_err.sh");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(&fake_ok, "#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(&fake_ok, fs::Permissions::from_mode(0o755)).unwrap();
            let prev_izelc = env::var_os("IZEL_PM_IZELC");
            env::set_var("IZEL_PM_IZELC", &fake_ok);
            assert!(execute_command(Command::Test {
                filter: None,
                threads: Some(2),
            })
            .is_ok());
            if let Some(v) = prev_izelc {
                env::set_var("IZEL_PM_IZELC", v);
            } else {
                env::remove_var("IZEL_PM_IZELC");
            }
        }
        // Parallel test_izel_project with 2 files + filter & error path
        fs::create_dir_all(d_iz.join("tests")).unwrap();
        fs::write(
            d_iz.join("tests/a.iz"),
            "@test\nforge t_a() -> int { give 0 }\n",
        )
        .unwrap();
        fs::write(
            d_iz.join("tests/b.iz"),
            "@test\nforge t_b() -> int { give 0 }\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(&fake_err, "#!/bin/sh\nexit 1\n").unwrap();
            fs::set_permissions(&fake_err, fs::Permissions::from_mode(0o755)).unwrap();
            let prev_izelc = env::var_os("IZEL_PM_IZELC");
            env::set_var("IZEL_PM_IZELC", &fake_ok);
            assert!(execute_command(Command::Test {
                filter: Some("t_".to_string()),
                threads: Some(2),
            })
            .is_ok());
            assert!(execute_command(Command::Test {
                filter: None,
                threads: Some(2),
            })
            .is_ok());
            env::set_var("IZEL_PM_IZELC", &fake_err);
            assert!(execute_command(Command::Test {
                filter: None,
                threads: Some(2),
            })
            .is_err());
            if let Some(v) = prev_izelc {
                env::set_var("IZEL_PM_IZELC", v);
            } else {
                env::remove_var("IZEL_PM_IZELC");
            }
        }

        // Publish validation error branches: broken path dep, missing entry, invalid semver, empty name, bad TOML, missing file
        fs::write(
            d_iz.join("Izel.toml"),
            "[package]\nname = \"iz_app_fw4\"\nversion = \"1.0.0\"\n[dependencies]\nmissing_dep = { path = \"./does_not_exist\" }\n",
        )
        .unwrap();
        assert!(execute_command(Command::Publish).is_err());

        fs::write(
            d_iz.join("Izel.toml"),
            "[package]\nname = \"iz_app_fw4\"\nversion = \"1.0\"\n",
        )
        .unwrap();
        assert!(execute_command(Command::Publish).is_err());

        fs::write(
            d_iz.join("Izel.toml"),
            "[package]\nname = \"iz_app_fw4\"\nversion = \"1.0.abc\"\n",
        )
        .unwrap();
        assert!(execute_command(Command::Publish).is_err());

        fs::write(
            d_iz.join("Izel.toml"),
            "[package]\nname = \"\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        assert!(execute_command(Command::Update).is_err());
        assert!(execute_command(Command::Publish).is_err());

        fs::write(
            d_iz.join("Izel.toml"),
            "[package]\nname = \"iz_app_fw4\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        fs::remove_file(d_iz.join("src/main.iz")).unwrap();
        assert!(execute_command(Command::Publish).is_err());

        fs::write(d_iz.join("Izel.toml"), "not valid = [toml\n").unwrap();
        assert!(execute_command(Command::Update).is_err());
        assert!(execute_command(Command::Publish).is_err());

        fs::remove_file(d_iz.join("Izel.toml")).unwrap();
        assert!(crate::sync_izel_lockfile().is_err());
        assert!(crate::validate_izel_publish_dry_run().is_err());
        env::set_current_dir(&orig).unwrap();

        let _ = fs::remove_dir_all(&base);
    }
}
