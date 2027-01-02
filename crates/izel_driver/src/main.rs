#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use anyhow::Result;
use clap::Parser;
use izel_session::{Session, SessionOptions};
use std::fmt::Write as _;

fn print_bannered_output(content: &str, label: &str) {
    println!("--- {} ---\n{}", label, content);
    println!("---------------\n");
}

fn is_quiet_logs(session: &Session) -> bool {
    session.options.quiet
        || session.options.bench_json
        || session.options.error_format.as_deref() == Some("json")
}

fn write_file_atomic(path: &std::path::Path, bytes: &[u8], is_bin: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    static ATOMIC_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = ATOMIC_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("out");
    let tmp_name = format!(".{}.izel-tmp-{}-{}", file_name, std::process::id(), seq);
    let tmp_path = path.with_file_name(tmp_name);
    let write_res: std::io::Result<()> = {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
    };
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    #[cfg(unix)]
    if is_bin {
        use std::os::unix::fs::PermissionsExt;
        let perms_res = metadata_checked(&tmp_path).and_then(|m| {
            let mut perms = m.permissions();
            perms.set_mode(0o755);
            set_permissions_checked(&tmp_path, perms)
        });
        if let Err(e) = perms_res {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e.into());
        }
    }
    #[cfg(not(unix))]
    let _ = is_bin;
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(())
}

fn emit_stdout(content: &str, banner: Option<&str>, quiet_logs: bool) {
    if let Some(label) = banner {
        if quiet_logs {
            if !content.is_empty() {
                println!("{}", content);
            }
        } else {
            print_bannered_output(content, label);
        }
    } else if !content.is_empty() {
        println!("{}", content);
    }
}

fn emit_output(session: &Session, content: &str, banner: Option<&str>) -> Result<()> {
    let quiet_logs = is_quiet_logs(session);
    if let Some(output_path) = &session.options.output {
        write_file_atomic(output_path, content.as_bytes(), false)?;
        if banner.is_some() && !quiet_logs {
            println!("Wrote output to {}", output_path.display());
        }
    } else {
        emit_stdout(content, banner, quiet_logs);
    }
    Ok(())
}

fn incremental_emit_label(session: &Session, emit_kind: Option<&str>) -> Option<&'static str> {
    if !session.options.incremental
        || session.options.run
        || session.options.test
        || session.options.bench
    {
        return None;
    }
    match emit_kind {
        Some("obj") => Some("obj"),
        Some("asm") => Some("asm"),
        Some("bin") => Some("bin"),
        Some("mir") => Some("mir"),
        Some("llvm") | Some("llvm-ir") | Some("ir") => Some("llvm"),
        None if session.options.output.is_some() => Some("bin"),
        None => Some("llvm"),
        _ => None,
    }
}

fn incremental_output_path(
    session: &Session,
    input_path: &std::path::Path,
    label: &str,
) -> Option<std::path::PathBuf> {
    match label {
        "obj" => Some(
            session
                .options
                .output
                .clone()
                .unwrap_or_else(|| input_path.with_extension("o")),
        ),
        "asm" => Some(
            session
                .options
                .output
                .clone()
                .unwrap_or_else(|| input_path.with_extension("s")),
        ),
        "bin" => Some(
            session
                .options
                .output
                .clone()
                .unwrap_or_else(|| input_path.with_extension("")),
        ),
        "mir" | "llvm" => session.options.output.clone(),
        _ => None,
    }
}

fn restore_cached_artifact(
    out_path: &std::path::Path,
    bytes: &[u8],
    is_bin: bool,
) -> anyhow::Result<()> {
    write_file_atomic(out_path, bytes, is_bin)
}

fn store_incremental_bytes(
    inc_state: &Option<(izel_query::IncrementalCache, String, &'static str)>,
    bytes: &[u8],
    quiet_logs: bool,
) {
    if let Some((cache, fp, label)) = inc_state {
        match cache.store(fp, label, bytes) {
            Ok(_) => {
                if !quiet_logs {
                    println!(
                        "Incremental cache miss ({}): stored in {}",
                        fp.get(..12).unwrap_or(fp.as_str()),
                        cache.root().display()
                    );
                }
            }
            Err(e) => eprintln!("warning: failed to store incremental cache entry: {}", e),
        }
    }
}

fn store_incremental_file(
    inc_state: &Option<(izel_query::IncrementalCache, String, &'static str)>,
    out_path: &std::path::Path,
    quiet_logs: bool,
) {
    if inc_state.is_some() {
        match std::fs::read(out_path) {
            Ok(bytes) => store_incremental_bytes(inc_state, &bytes, quiet_logs),
            Err(e) => eprintln!(
                "warning: failed to read {} for incremental cache: {}",
                out_path.display(),
                e
            ),
        }
    }
}

fn sanitize_finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

struct TempObjGuard {
    path: std::path::PathBuf,
}

impl TempObjGuard {
    fn create() -> std::io::Result<Self> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self::create_in(&std::env::temp_dir(), &COUNTER)
    }

    fn create_in(
        dir: &std::path::Path,
        counter: &std::sync::atomic::AtomicU64,
    ) -> std::io::Result<Self> {
        Self::create_in_with_limit(dir, counter, 64)
    }

    fn create_in_with_limit(
        dir: &std::path::Path,
        counter: &std::sync::atomic::AtomicU64,
        max_attempts: usize,
    ) -> std::io::Result<Self> {
        let pid = std::process::id();
        for _ in 0..max_attempts {
            let seq = counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = dir.join(format!("izel_tmp_{}_{}.o", pid, seq));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(Self { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "exhausted temp object file candidates",
        ))
    }

    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempObjGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn main() -> Result<()> {
    let options = SessionOptions::parse();
    let session = Session::new(options);

    if session.options.abi_version {
        println!("izelc {}", env!("CARGO_PKG_VERSION"));
        println!("runtime_abi: {}", izel_session::IZEL_RUNTIME_ABI_VERSION);
        println!(
            "language_freeze: {}",
            izel_session::IZEL_LANGUAGE_FREEZE_SPEC
        );
        println!("target_arch: {}", std::env::consts::ARCH);
        println!("target_os: {}", std::env::consts::OS);
        return Ok(());
    }

    if let Some(code) = &session.options.explain {
        if let Some(entry) = izel_diagnostics::lookup_code(code) {
            println!(
                "{} [{}]: {}",
                entry.code,
                entry.category.as_str(),
                entry.title
            );
            println!();
            println!("{}", entry.explanation);
            return Ok(());
        }
        anyhow::bail!(
            "Unknown diagnostic code '{}'. Try e.g. E0301 or W0009.",
            code
        );
    }

    let quiet_logs = is_quiet_logs(&session);
    if !quiet_logs
        && !matches!(
            session.options.command,
            Some(izel_session::Command::Lsp | izel_session::Command::Fmt { .. })
        )
    {
        println!("⬡ Izel Compiler (izelc) — Active Prototype Pipeline.");
        println!("Creator: @VoxDroid <izeno.contact@gmail.com>");
        println!("Repository: https://github.com/VoxDroid/izel\n");
    }

    if session.options.test && session.options.output.is_some() {
        anyhow::bail!("--test (JIT) cannot be combined with -o/--output");
    }
    if session.options.test && session.options.emit.is_some() {
        anyhow::bail!("--test (JIT) cannot be combined with --emit");
    }
    if session.options.test_filter.is_some() && !session.options.test {
        anyhow::bail!("--test-filter requires --test");
    }
    if session.options.run && session.options.test {
        anyhow::bail!("--run cannot be combined with --test");
    }
    if session.options.bench && session.options.test {
        anyhow::bail!("--bench cannot be combined with --test");
    }
    if session.options.run && session.options.output.is_some() {
        anyhow::bail!("--run (JIT) cannot be combined with -o/--output");
    }
    if session.options.run && session.options.emit.is_some() {
        anyhow::bail!("--run (JIT) cannot be combined with --emit");
    }
    if session.options.bench && session.options.run {
        anyhow::bail!("--bench cannot be combined with --run");
    }
    if session.options.bench && session.options.output.is_some() {
        anyhow::bail!("--bench (JIT) cannot be combined with -o/--output");
    }
    if session.options.bench && session.options.emit.is_some() {
        anyhow::bail!("--bench (JIT) cannot be combined with --emit");
    }
    if session.options.bench && session.options.bench_iters == 0 {
        anyhow::bail!("--bench-iters must be a positive integer");
    }
    if session.options.bench_filter.is_some() && !session.options.bench {
        anyhow::bail!("--bench-filter requires --bench");
    }
    if session.options.bench_json && !session.options.bench {
        anyhow::bail!("--bench-json requires --bench");
    }

    if let Some(cmd) = &session.options.command {
        match cmd {
            izel_session::Command::Fmt { input, check } => {
                let source = std::fs::read_to_string(input)?;
                let formatted = izel_fmt::format_source(&source);
                if *check {
                    if source != formatted {
                        anyhow::bail!("formatting check failed for {}", input.display());
                    }
                    return Ok(());
                }
                print!("{}", formatted);
                return Ok(());
            }
            izel_session::Command::Lsp => {
                izel_lsp::run_server_sync();
                return Ok(());
            }
            izel_session::Command::Deps { manifest_path } => {
                let toml_str = std::fs::read_to_string(manifest_path)?;
                let manifest = izel_pm::parse_manifest(&toml_str).map_err(anyhow::Error::msg)?;
                if !quiet_logs {
                    println!(
                        "Loaded manifest for package: {} v{}",
                        manifest.package.name, manifest.package.version
                    );
                }
                izel_pm::resolve_dependencies_with_registry(
                    &manifest.dependencies,
                    &manifest.registry,
                )
                .map_err(anyhow::Error::msg)?;
                return Ok(());
            }
        }
    }

    let emit_kind = session.options.emit.as_deref();
    if let Some(kind) = emit_kind {
        match kind {
            "tokens" | "cst" | "ast" | "hir" | "mir" | "llvm-ir" | "llvm" | "ir" | "obj"
            | "asm" | "bin" | "query-stats" | "lint" | "doc" | "doc-html" => {}
            other => {
                anyhow::bail!(
                    "Unsupported --emit target '{}'. Expected one of: tokens, cst, ast, hir, mir, llvm-ir, llvm, ir, obj, asm, bin, query-stats, lint, doc, doc-html",
                    other
                );
            }
        }
    }
    if let Some(fmt) = session.options.error_format.as_deref() {
        if !matches!(fmt, "human" | "json") {
            anyhow::bail!(
                "Unsupported --error-format '{}'. Expected 'human' or 'json'",
                fmt
            );
        }
    }
    if !matches!(
        session.options.opt.as_str(),
        "0" | "1" | "2" | "3" | "s" | "z"
    ) {
        anyhow::bail!(
            "Unsupported optimization level '-O {}'. Expected one of: 0, 1, 2, 3, s, z",
            session.options.opt
        );
    }

    let input_path = session
        .options
        .input
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Input file required for compilation"))?;
    let mut query_db = izel_query::Database::new();
    let input_key = input_path.to_string_lossy().to_string();
    let raw_source = std::fs::read_to_string(input_path)?;
    let source_arc = query_db
        .execute(&format!("source:{input_key}"), |_| Ok(raw_source))
        .expect("acyclic source query");
    let source = (*source_arc).clone();
    let source_id = izel_span::SourceId(0);
    if !quiet_logs {
        println!("Lexing file: {:?}", session.options.input);
    }
    query_db.record_dependency(
        &format!("tokens:{input_key}"),
        &format!("source:{input_key}"),
    );
    let tokens_arc = query_db
        .execute(&format!("tokens:{input_key}"), |_| {
            let mut lexer = izel_lexer::Lexer::new(&source, source_id);
            let mut tokens = Vec::new();
            loop {
                let token = lexer.next_token();
                let kind = token.kind;
                tokens.push(token);
                if kind == izel_lexer::TokenKind::Eof {
                    break;
                }
            }
            Ok(tokens)
        })
        .expect("acyclic tokens query");
    let tokens = (*tokens_arc).clone();

    if emit_kind == Some("tokens") {
        let rendered = format!("{:#?}", tokens);
        emit_output(&session, &rendered, Some("Tokens"))?;
        return Ok(());
    }

    if !quiet_logs {
        println!("Parsing CST...");
    }
    query_db.record_dependency(&format!("cst:{input_key}"), &format!("tokens:{input_key}"));
    let cst_arc = query_db
        .execute(&format!("cst:{input_key}"), |_| {
            let mut parser = izel_parser::Parser::new(tokens, source.to_string());
            Ok(parser.parse_source_file())
        })
        .expect("acyclic cst query");
    let cst = (*cst_arc).clone();

    if emit_kind == Some("cst") {
        let mut rendered = String::new();
        format_cst(
            &izel_parser::cst::SyntaxElement::Node(cst.clone()),
            0,
            &mut rendered,
        );
        emit_output(&session, &rendered, Some("CST"))?;
        return Ok(());
    }

    if !quiet_logs {
        println!("Resolving symbols...");
    }
    let base_path = std::path::Path::new(input_path)
        .parent()
        .map(|p| p.to_path_buf());
    let mut resolver = izel_resolve::Resolver::new(base_path);
    resolver.resolve_source_file(&cst, &source);

    if !quiet_logs {
        println!("Desugaring AST...");
    }
    query_db.record_dependency(&format!("ast:{input_key}"), &format!("cst:{input_key}"));
    let ast_arc = query_db
        .execute(&format!("ast:{input_key}"), |_| {
            let ast_lowerer = izel_ast_lower::Lowerer::new(&source);
            Ok(ast_lowerer.lower_module(&cst))
        })
        .expect("acyclic ast query");
    let ast = (*ast_arc).clone();

    if emit_kind == Some("ast") {
        let rendered = format!("{:#?}", ast);
        emit_output(&session, &rendered, Some("AST"))?;
        return Ok(());
    }

    if emit_kind == Some("lint") {
        let manager = izel_lint::default_lint_manager();
        let diags = manager.run(&ast);
        let json_mode = session.options.error_format.as_deref() == Some("json");
        let file_str = input_path.to_string_lossy();
        let rendered = diags
            .iter()
            .map(|d| format_lint_diagnostic_with_file(d, json_mode, Some(file_str.as_ref())))
            .collect::<Vec<_>>()
            .join("\n");
        emit_output(
            &session,
            &rendered,
            if json_mode { None } else { Some("Lint") },
        )?;
        return Ok(());
    }

    if emit_kind == Some("doc") {
        let mut generator = izel_doc::DocGenerator::new();
        let rendered = generator.generate(&ast);
        emit_output(&session, &rendered, Some("Doc"))?;
        return Ok(());
    }

    if emit_kind == Some("doc-html") {
        let mut generator = izel_doc::DocGenerator::new();
        let title = input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("module");
        let rendered = generator.generate_html(title, &ast);
        emit_output(&session, &rendered, Some("DocHtml"))?;
        return Ok(());
    }

    let inc_state: Option<(izel_query::IncrementalCache, String, &'static str)> =
        if let Some(label) = incremental_emit_label(&session, emit_kind) {
            let cache_root = session
                .options
                .cache_dir
                .clone()
                .unwrap_or_else(|| std::path::PathBuf::from(".izel-cache"));
            let cache = izel_query::IncrementalCache::new(cache_root);
            let mut sources = std::collections::BTreeMap::new();
            sources.insert(input_key.clone(), source.clone());
            {
                let loaded_by_path = resolver
                    .loaded_csts_by_path
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for (mod_path, (_, mod_src)) in loaded_by_path.iter() {
                    sources.insert(format!("mod:{}", mod_path.display()), mod_src.clone());
                }
            }
            if let Ok(cc) = std::env::var("IZEL_CC") {
                sources.insert("env:IZEL_CC".to_string(), cc);
            }
            let fp_input = izel_query::BuildFingerprintInput {
                compiler_version: env!("CARGO_PKG_VERSION").to_string(),
                emit_kind: label.to_string(),
                opt_level: session.options.opt.clone(),
                debug: session.options.debug,
                lto: session.options.lto,
                strip: session.options.strip,
                no_std: session.options.no_std,
                check_effects: session.options.effects_checked(),
                check_contracts: session.options.contracts_checked(),
                keep_witnesses: session.options.keep_witnesses,
                edition: session.options.edition.clone(),
                target: session.options.target.clone(),
                target_cpu: session.options.target_cpu.clone(),
                sources,
            };
            let fp = fp_input.compute_fingerprint();
            if let Some(cached_bytes) = cache.lookup_for_kind(&fp, label) {
                if let Some(out_path) = incremental_output_path(&session, input_path, label) {
                    restore_cached_artifact(&out_path, &cached_bytes, label == "bin")?;
                    if !quiet_logs {
                        println!(
                            "Incremental cache hit ({}): {}",
                            fp.get(..12).unwrap_or(fp.as_str()),
                            out_path.display()
                        );
                    }
                } else {
                    let text = String::from_utf8_lossy(&cached_bytes);
                    let banner = if label == "mir" { "MIR" } else { "LLVM IR" };
                    emit_stdout(&text, Some(banner), quiet_logs);
                    if !quiet_logs {
                        println!(
                            "Incremental cache hit ({}): stdout",
                            fp.get(..12).unwrap_or(fp.as_str())
                        );
                    }
                }
                return Ok(());
            }
            Some((cache, fp, label))
        } else {
            None
        };

    if !quiet_logs {
        println!("Type checking...");
    }
    let mut typeck = izel_typeck::TypeChecker::with_builtins();
    typeck.span_to_def = resolver.def_ids.clone();

    // Memoize all loaded modules keyed by canonical path so same-basename and identical-source modules stay distinct
    let mut memoized_asts_by_path: std::collections::HashMap<
        std::path::PathBuf,
        std::sync::Arc<izel_parser::ast::Module>,
    > = std::collections::HashMap::new();
    let loaded_csts_by_path_tc = resolver
        .loaded_csts_by_path
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (mod_path, (mod_cst, mod_source)) in loaded_csts_by_path_tc.iter() {
        let mod_key = mod_path.display().to_string();
        let mod_ast = query_db
            .execute(&format!("ast_mod_path:{mod_key}"), |_| {
                let mod_ast_lowerer = izel_ast_lower::Lowerer::new(mod_source);
                Ok(mod_ast_lowerer.lower_module(mod_cst))
            })
            .expect("acyclic module ast query");
        memoized_asts_by_path.insert(mod_path.clone(), mod_ast);
    }
    drop(loaded_csts_by_path_tc);

    // Collect all loaded modules as ASTs for type checking by canonical path without double-lowering
    let mut ast_modules = std::collections::HashMap::new();
    let loaded_module_paths = resolver
        .loaded_module_paths
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (name, mod_paths) in loaded_module_paths.iter() {
        let mut combined = izel_parser::ast::Module { items: Vec::new() };
        for mod_path in mod_paths {
            let ast_mod = require_cached_ast(
                memoized_asts_by_path.get(mod_path),
                "AST for module",
                &mod_path.display().to_string(),
            )
            .expect("module AST cached during resolution");
            combined.items.extend(ast_mod.items.iter().cloned());
        }
        ast_modules.insert(name.clone(), combined);
    }

    // Drop the lock before calling typecheck, as it might draw more modules (though not currently)
    drop(loaded_module_paths);

    let loaded_sources = read_loaded_sources(&resolver.loaded_sources_by_id);
    let mod_asts_by_path: std::collections::HashMap<
        std::path::PathBuf,
        izel_parser::ast::Module,
        _,
    > = memoized_asts_by_path
        .into_iter()
        .map(|(k, v)| (k, (*v).clone()))
        .collect();

    typeck.draw_target_paths = resolver.draw_target_paths.clone();
    typeck.ast_modules_by_path = mod_asts_by_path.clone();
    typeck.check_project(&ast, ast_modules.clone());

    let mut drawn_mod_paths: Vec<std::path::PathBuf> = mod_asts_by_path.keys().cloned().collect();
    drawn_mod_paths.sort();
    {
        let loaded_csts_by_path_check = resolver
            .loaded_csts_by_path
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for mod_path in &drawn_mod_paths {
            let file_id = loaded_sources
                .iter()
                .find(|(_, p, _)| p == mod_path)
                .map(|(id, _, _)| izel_span::SourceId(*id))
                .unwrap_or(izel_span::SourceId(0));
            if let Some(mut err_span) = loaded_csts_by_path_check
                .get(mod_path)
                .and_then(|(cst, _)| find_first_error_span(cst))
            {
                err_span.source_id = file_id;
                let diag =
                    izel_diagnostics::error_with_code("E0101", "syntax error in drawn module")
                        .with_label(izel_diagnostics::primary_label(err_span, "parse error"));
                typeck.diagnostics.push(diag);
                continue;
            }
            let mod_ast = &mod_asts_by_path[mod_path];
            let mut mod_typeck = izel_typeck::TypeChecker::with_builtins();
            mod_typeck.span_to_def = resolver.def_ids.clone();
            mod_typeck.draw_target_paths = resolver.draw_target_paths.clone();
            mod_typeck.ast_modules_by_path = mod_asts_by_path.clone();
            mod_typeck.check_project(mod_ast, ast_modules.clone());
            for diag in mod_typeck.diagnostics {
                typeck
                    .diagnostics
                    .push(anchor_diagnostic_to_file(diag, file_id));
            }
        }
    }

    if !typeck.diagnostics.is_empty() {
        let json_mode = session.options.error_format.as_deref() == Some("json");
        let source_map = build_diagnostic_source_map(input_path, &source, &loaded_sources);
        let fallback_file = input_path.to_string_lossy();
        for diag in &typeck.diagnostics {
            if json_mode {
                let diag_file = diag
                    .labels
                    .first()
                    .map(|l| {
                        resolve_diagnostic_file(&source_map, l.file_id, fallback_file.as_ref())
                    })
                    .unwrap_or(fallback_file.as_ref());
                eprintln!(
                    "{}",
                    format_lint_diagnostic_with_file(diag, true, Some(diag_file))
                );
            } else {
                let code = izel_diagnostics::resolved_code(diag);
                let tagged = diag.clone().with_code(code);
                izel_diagnostics::emit(&source_map, &tagged);
            }
        }
        std::process::exit(1);
    }

    if !quiet_logs {
        println!("Lowering AST to HIR...");
    }
    let hir_lowerer = izel_hir::lower::HirLowerer::new(&resolver, &typeck.def_types);
    let mut all_hir_items = Vec::new();

    // Lower primary module (memoized in query_db)
    query_db.record_dependency(&format!("hir:{input_key}"), &format!("ast:{input_key}"));
    let primary_hir = query_db
        .execute(&format!("hir:{input_key}"), |_| {
            Ok(hir_lowerer.lower_module(&ast))
        })
        .expect("acyclic primary hir query");
    all_hir_items.extend(primary_hir.items.clone());

    // Lower all loaded modules keyed by canonical path (reusing memoized ASTs from query_db)
    let loaded_csts_by_path = resolver
        .loaded_csts_by_path
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for mod_path in loaded_csts_by_path.keys() {
        let mod_key = mod_path.display().to_string();
        if !quiet_logs {
            println!("Lowering module to HIR: {}", mod_key);
        }
        let mod_ast = require_cached_ast(
            query_db.fetch::<izel_parser::ast::Module>(&format!("ast_mod_path:{mod_key}")),
            "module AST",
            &mod_key,
        )
        .expect("module AST cached during HIR lowering");
        query_db.record_dependency(
            &format!("hir_mod_path:{mod_key}"),
            &format!("ast_mod_path:{mod_key}"),
        );
        let mod_hir = query_db
            .execute(&format!("hir_mod_path:{mod_key}"), |_| {
                Ok(hir_lowerer.lower_module(&mod_ast))
            })
            .expect("acyclic module hir query");
        all_hir_items.extend(mod_hir.items.clone());
    }
    drop(loaded_csts_by_path);

    let hir_module = izel_hir::HirModule {
        items: all_hir_items,
    };

    if emit_kind == Some("hir") {
        let rendered = format!("{:#?}", hir_module);
        emit_output(&session, &rendered, Some("HIR"))?;
        return Ok(());
    }

    if emit_kind == Some("query-stats") {
        let stats = query_db.stats();
        let ast_deps = query_db.dependencies_of(&format!("ast:{input_key}"));
        let hir_deps = query_db.dependencies_of(&format!("hir:{input_key}"));
        let rendered = format!(
            "revision: {}\nhits: {}\nmisses: {}\ninvalidations: {}\nast_deps: {}\nhir_deps: {}",
            query_db.revision(),
            stats.hits,
            stats.misses,
            stats.invalidations,
            ast_deps.join(", "),
            hir_deps.join(", "),
        );
        emit_output(&session, &rendered, Some("QueryStats"))?;
        return Ok(());
    }

    if session.options.no_std && !quiet_logs {
        println!("Mode: #![no_std]");
    }
    if session.options.check_effects && !quiet_logs {
        println!("Mode: strict effect verification enabled");
    }
    if !quiet_logs {
        println!("Borrow checking & lowering to MIR...");
    }
    let mut mir_lowerer = izel_mir::lower::MirLowerer::new();
    mir_lowerer.check_contracts = session.options.contracts_checked();
    {
        fn collect_shapes(
            items: &[izel_hir::HirItem],
            shapes: &mut std::collections::HashMap<String, izel_resolve::DefId>,
        ) {
            for item in items {
                match item {
                    izel_hir::HirItem::Shape(sh) => {
                        shapes.insert(sh.name.clone(), sh.def_id);
                    }
                    izel_hir::HirItem::Ward(w) => collect_shapes(&w.items, shapes),
                    _ => {}
                }
            }
        }
        fn register_drop_hooks(
            items: &[izel_hir::HirItem],
            shapes: &std::collections::HashMap<String, izel_resolve::DefId>,
            mir_lowerer: &mut izel_mir::lower::MirLowerer,
        ) {
            for item in items {
                match item {
                    izel_hir::HirItem::Forge(f) => {
                        if let Some(shape_name) = f.name.strip_suffix("_drop") {
                            if let Some(&shape_def_id) = shapes.get(shape_name) {
                                let valid_param = f.params.len() == 1
                                    && matches!(
                                        &f.params[0].ty,
                                        izel_typeck::type_system::Type::Adt(def_id)
                                            if *def_id == shape_def_id
                                    );
                                let valid_ret = matches!(
                                    f.ret_type,
                                    izel_typeck::type_system::Type::Prim(
                                        izel_typeck::type_system::PrimType::Void
                                    )
                                );
                                if valid_param && valid_ret {
                                    mir_lowerer.register_drop_hook(shape_def_id, f.name.clone());
                                }
                            }
                        }
                    }
                    izel_hir::HirItem::Ward(w) => {
                        register_drop_hooks(&w.items, shapes, mir_lowerer)
                    }
                    _ => {}
                }
            }
        }
        let mut shapes = std::collections::HashMap::new();
        collect_shapes(&hir_module.items, &mut shapes);
        register_drop_hooks(&hir_module.items, &shapes, &mut mir_lowerer);
    }
    let mut borrow_checker = izel_borrow::BorrowChecker::new();
    let mut mir_bodies = std::collections::HashMap::new();

    let run_mir_opt = session.options.opt != "0";
    let borrow_json_mode = session.options.error_format.as_deref() == Some("json");
    let mut borrow_source_map: Option<izel_span::SourceMap> = None;

    #[allow(clippy::too_many_arguments)]
    fn collect_mir(
        items: &[izel_hir::HirItem],
        mir_lowerer: &mut izel_mir::lower::MirLowerer,
        borrow_checker: &mut izel_borrow::BorrowChecker,
        mir_bodies: &mut std::collections::HashMap<izel_resolve::DefId, izel_mir::MirBody>,
        run_mir_opt: bool,
        json_mode: bool,
        input_path: &std::path::Path,
        source: &str,
        loaded_sources_lock: &std::sync::RwLock<Vec<(u32, std::path::PathBuf, String)>>,
        source_map: &mut Option<izel_span::SourceMap>,
    ) -> bool {
        let mut has_errors = false;
        for item in items {
            match item {
                izel_hir::HirItem::Forge(f) => {
                    let mut mir = mir_lowerer.lower_forge(f);
                    if let Err(errors) = borrow_checker.check(&mir) {
                        has_errors = true;
                        for err in errors {
                            let code = izel_diagnostics::infer_error_code(&err);
                            let msg = format!("Borrow Check Error in '{}': {}", f.name, err);
                            if json_mode {
                                let sm = source_map.get_or_insert_with(|| {
                                    let loaded = read_loaded_sources(loaded_sources_lock);
                                    build_diagnostic_source_map(input_path, source, &loaded)
                                });
                                let fallback_file = input_path.to_string_lossy();
                                let diag_file = resolve_diagnostic_file(
                                    sm,
                                    f.name_span.source_id,
                                    fallback_file.as_ref(),
                                );
                                eprintln!(
                                    "{{\"severity\":\"error\",\"code\":\"{}\",\"message\":\"{}\",\"file\":\"{}\",\"span\":{{\"start\":{},\"end\":{}}}}}",
                                    code,
                                    json_escape(&msg),
                                    json_escape(diag_file),
                                    f.name_span.lo.0,
                                    f.name_span.hi.0
                                );
                            } else {
                                let sm = source_map.get_or_insert_with(|| {
                                    let loaded = read_loaded_sources(loaded_sources_lock);
                                    build_diagnostic_source_map(input_path, source, &loaded)
                                });
                                let diag = izel_diagnostics::Diagnostic::error()
                                    .with_code(code)
                                    .with_message(msg)
                                    .with_labels(vec![izel_diagnostics::primary_label(
                                        f.name_span,
                                        err,
                                    )]);
                                izel_diagnostics::emit(sm, &diag);
                            }
                        }
                    }
                    if f.body.is_some() && run_mir_opt {
                        izel_opt::optimize_mir(&mut mir);
                        izel_mir::optim::Tco::run_for_name(&mut mir, &f.name);
                        izel_mir::optim::SelfRecInline::run_for_name(&mut mir, &f.name);
                    }
                    mir_bodies.insert(f.def_id, mir.clone());
                }
                izel_hir::HirItem::Ward(w) => {
                    has_errors |= collect_mir(
                        &w.items,
                        mir_lowerer,
                        borrow_checker,
                        mir_bodies,
                        run_mir_opt,
                        json_mode,
                        input_path,
                        source,
                        loaded_sources_lock,
                        source_map,
                    );
                }
                _ => {}
            }
        }
        has_errors
    }

    let has_borrow_errors = collect_mir(
        &hir_module.items,
        &mut mir_lowerer,
        &mut borrow_checker,
        &mut mir_bodies,
        run_mir_opt,
        borrow_json_mode,
        input_path,
        &source,
        &resolver.loaded_sources_by_id,
        &mut borrow_source_map,
    );

    if has_borrow_errors {
        if borrow_json_mode {
            std::process::exit(1);
        }
        anyhow::bail!("compilation aborted due to borrow check error(s)");
    }

    if emit_kind == Some("mir") {
        let rendered = format!("{:#?}", mir_bodies);
        store_incremental_bytes(&inc_state, rendered.as_bytes(), quiet_logs);
        emit_output(&session, &rendered, Some("MIR"))?;
        return Ok(());
    }

    if !quiet_logs {
        println!("Generating LLVM IR...");
    }
    let context = inkwell::context::Context::create();
    let mut codegen = izel_codegen::Codegen::new(&context, "main", &source);
    if session.options.debug {
        let filename = input_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("main.iz");
        let directory = input_path
            .parent()
            .and_then(non_empty_utf8_path)
            .unwrap_or(".");
        codegen.enable_debug_info(filename, directory, session.options.opt != "0");
    }
    if let Some(triple) = &session.options.target {
        if session.options.run || session.options.test || session.options.bench {
            anyhow::bail!(
                "--run/--test/--bench (JIT) cannot be combined with cross-compilation --target '{}'",
                triple
            );
        }
        codegen
            .module
            .set_triple(&inkwell::targets::TargetTriple::create(triple));
    }
    codegen.gen_module(&hir_module, &mir_bodies)?;

    let llvm_opt = match session.options.opt.as_str() {
        "1" => inkwell::OptimizationLevel::Less,
        "2" => inkwell::OptimizationLevel::Default,
        "3" | "s" | "z" => inkwell::OptimizationLevel::Aggressive,
        _ => inkwell::OptimizationLevel::None,
    };
    let strip_symbols = session.options.strip && !session.options.debug;

    match emit_kind {
        Some("obj") => {
            let _ = codegen.ensure_c_main_wrapper();
            let out_path = session
                .options
                .output
                .clone()
                .unwrap_or_else(|| input_path.with_extension("o"));
            codegen.emit_to_file(
                &out_path,
                inkwell::targets::FileType::Object,
                session.options.target.as_deref(),
                session.options.target_cpu.as_deref(),
                llvm_opt,
                session.options.lto,
            )?;
            store_incremental_file(&inc_state, &out_path, quiet_logs);
            if !quiet_logs {
                println!("Wrote object file to {}", out_path.display());
            }
            return Ok(());
        }
        Some("asm") => {
            let out_path = session
                .options
                .output
                .clone()
                .unwrap_or_else(|| input_path.with_extension("s"));
            codegen.emit_to_file(
                &out_path,
                inkwell::targets::FileType::Assembly,
                session.options.target.as_deref(),
                session.options.target_cpu.as_deref(),
                llvm_opt,
                session.options.lto,
            )?;
            store_incremental_file(&inc_state, &out_path, quiet_logs);
            if !quiet_logs {
                println!("Wrote assembly to {}", out_path.display());
            }
            return Ok(());
        }
        Some("bin") => {
            let _ = codegen.ensure_c_main_wrapper();
            let out_path = session
                .options
                .output
                .clone()
                .unwrap_or_else(|| input_path.with_extension(""));
            let obj_guard = TempObjGuard::create()?;
            codegen.emit_to_file(
                obj_guard.path(),
                inkwell::targets::FileType::Object,
                session.options.target.as_deref(),
                session.options.target_cpu.as_deref(),
                llvm_opt,
                session.options.lto,
            )?;
            izel_codegen::Codegen::link_executable(obj_guard.path(), &out_path, strip_symbols)?;
            store_incremental_file(&inc_state, &out_path, quiet_logs);
            if !quiet_logs {
                println!("Wrote executable to {}", out_path.display());
            }
            return Ok(());
        }
        None if !session.options.run && !session.options.test && !session.options.bench => {
            if let Some(out_path) = session.options.output.as_ref() {
                let _ = codegen.ensure_c_main_wrapper();
                let obj_guard = TempObjGuard::create()?;
                codegen.emit_to_file(
                    obj_guard.path(),
                    inkwell::targets::FileType::Object,
                    session.options.target.as_deref(),
                    session.options.target_cpu.as_deref(),
                    llvm_opt,
                    session.options.lto,
                )?;
                izel_codegen::Codegen::link_executable(obj_guard.path(), out_path, strip_symbols)?;
                store_incremental_file(&inc_state, out_path, quiet_logs);
                if !quiet_logs {
                    println!("Wrote executable to {}", out_path.display());
                }
                return Ok(());
            }
        }
        _ => {}
    }

    if session.options.bench {
        fn collect_bench_names(
            items: &[izel_hir::HirItem],
            filter: Option<&str>,
            out: &mut Vec<String>,
        ) {
            for item in items {
                match item {
                    izel_hir::HirItem::Forge(f) => {
                        let is_bench = f.attributes.iter().any(|a| a.name == "bench");
                        if is_bench && filter.is_none_or(|sub| f.name.contains(sub)) {
                            out.push(f.name.clone());
                        }
                    }
                    izel_hir::HirItem::Ward(w) => {
                        collect_bench_names(&w.items, filter, out);
                    }
                    _ => {}
                }
            }
        }

        let mut bench_names = Vec::new();
        collect_bench_names(
            &hir_module.items,
            session.options.bench_filter.as_deref(),
            &mut bench_names,
        );

        let outcomes = if bench_names.is_empty() {
            Vec::new()
        } else {
            codegen.run_jit_bench_suite(
                &bench_names,
                session.options.bench_warmup,
                session.options.bench_iters,
                llvm_opt,
                session.options.lto,
            )?
        };

        let failed = outcomes.iter().filter(|o| o.error.is_some()).count();
        let measured = outcomes.len() - failed;

        if session.options.bench_json {
            let mut entries = Vec::with_capacity(outcomes.len());
            for o in &outcomes {
                let name_esc = json_escape(&o.name);
                let err_json = match &o.error {
                    Some(e) => format!("\"{}\"", json_escape(e)),
                    None => "null".to_string(),
                };
                let mean_ns = sanitize_finite(o.mean_ns);
                let ops_per_sec = sanitize_finite(o.ops_per_sec);
                entries.push(format!(
                    "{{\"name\":\"{}\",\"warmup\":{},\"iterations\":{},\"min_ns\":{},\"median_ns\":{},\"mean_ns\":{:.2},\"p95_ns\":{},\"max_ns\":{},\"total_ns\":{},\"ops_per_sec\":{:.2},\"error\":{}}}",
                    name_esc,
                    o.warmup,
                    o.iterations,
                    o.min_ns,
                    o.median_ns,
                    mean_ns,
                    o.p95_ns,
                    o.max_ns,
                    o.total_ns,
                    ops_per_sec,
                    err_json
                ));
            }
            println!(
                "{{\"measured\":{},\"failed\":{},\"benchmarks\":[{}]}}",
                measured,
                failed,
                entries.join(",")
            );
        } else if !is_quiet_logs(&session) {
            println!("running {} benchmark(s)", bench_names.len());
            for o in &outcomes {
                if let Some(err) = &o.error {
                    println!("bench {} ... FAILED ({})", o.name, err);
                } else {
                    println!(
                        "bench {} ... median {} ns/iter (mean {:.1} ns, p95 {} ns, min {} ns, max {} ns, {:.0} ops/s, {} iters)",
                        o.name,
                        o.median_ns,
                        o.mean_ns,
                        o.p95_ns,
                        o.min_ns,
                        o.max_ns,
                        o.ops_per_sec,
                        o.iterations
                    );
                }
            }
            let summary_status = if failed == 0 { "ok" } else { "FAILED" };
            println!(
                "bench result: {}. {} measured; {} failed",
                summary_status, measured, failed
            );
        }

        if failed > 0 {
            anyhow::bail!("{} benchmark(s) failed", failed);
        }
        return Ok(());
    }

    if session.options.test {
        fn collect_test_names(
            items: &[izel_hir::HirItem],
            filter: Option<&str>,
            out: &mut Vec<String>,
        ) {
            for item in items {
                match item {
                    izel_hir::HirItem::Forge(f) => {
                        let is_test = f.attributes.iter().any(|a| a.name == "test");
                        if is_test && filter.is_none_or(|sub| f.name.contains(sub)) {
                            out.push(f.name.clone());
                        }
                    }
                    izel_hir::HirItem::Ward(w) => {
                        collect_test_names(&w.items, filter, out);
                    }
                    _ => {}
                }
            }
        }

        let mut test_names = Vec::new();
        collect_test_names(
            &hir_module.items,
            session.options.test_filter.as_deref(),
            &mut test_names,
        );
        if !quiet_logs {
            println!("running {} test(s)", test_names.len());
        }
        if test_names.is_empty() {
            if !quiet_logs {
                println!("test result: ok. 0 passed; 0 failed");
            }
            return Ok(());
        }
        let outcomes = codegen.run_jit_test_suite(&test_names, llvm_opt, session.options.lto)?;
        let mut passed = 0usize;
        let mut failed = 0usize;
        for outcome in &outcomes {
            if outcome.passed {
                passed += 1;
                if !quiet_logs {
                    println!("test {} ... ok", outcome.name);
                }
            } else {
                failed += 1;
                if !quiet_logs {
                    if let Some(err) = &outcome.error {
                        println!("test {} ... FAILED ({})", outcome.name, err);
                    } else {
                        println!(
                            "test {} ... FAILED (exit code {})",
                            outcome.name, outcome.exit_code
                        );
                    }
                }
            }
        }
        let summary_status = if failed == 0 { "ok" } else { "FAILED" };
        if !quiet_logs {
            println!(
                "test result: {}. {} passed; {} failed",
                summary_status, passed, failed
            );
        }
        if failed > 0 {
            anyhow::bail!("{} test(s) failed", failed);
        }
        return Ok(());
    }

    let ir = codegen.emit_llvm_ir();
    store_incremental_bytes(&inc_state, ir.as_bytes(), quiet_logs);
    emit_output(&session, &ir, Some("LLVM IR"))?;

    if session.options.run {
        codegen.run_jit_with_opt(llvm_opt, session.options.lto)?;
    }

    Ok(())
}

fn format_cst(element: &izel_parser::cst::SyntaxElement, indent: usize, out: &mut String) {
    let space = "  ".repeat(indent);
    match element {
        izel_parser::cst::SyntaxElement::Node(node) => {
            let _ = writeln!(out, "{}{:?}", space, node.kind);
            for child in &node.children {
                format_cst(child, indent + 1, out);
            }
        }
        izel_parser::cst::SyntaxElement::Token(token) => {
            let _ = writeln!(out, "{}{:?}", space, token.kind);
        }
    }
}

#[allow(dead_code)]
fn print_cst(element: &izel_parser::cst::SyntaxElement, indent: usize) {
    let mut out = String::new();
    format_cst(element, indent, &mut out);
    print!("{}", out);
}

#[cfg(test)]
thread_local! {
    static FORCE_DRV_PERM_FAIL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

#[cfg(unix)]
fn metadata_checked(path: &std::path::Path) -> std::io::Result<std::fs::Metadata> {
    #[cfg(test)]
    if FORCE_DRV_PERM_FAIL.with(|c| c.get() == 1) {
        FORCE_DRV_PERM_FAIL.with(|c| c.set(0));
        return Err(std::io::Error::other("injected metadata error"));
    }
    std::fs::metadata(path)
}

#[cfg(unix)]
fn set_permissions_checked(
    path: &std::path::Path,
    perms: std::fs::Permissions,
) -> std::io::Result<()> {
    #[cfg(test)]
    if FORCE_DRV_PERM_FAIL.with(|c| c.get() == 2) {
        FORCE_DRV_PERM_FAIL.with(|c| c.set(0));
        return Err(std::io::Error::other("injected set_permissions error"));
    }
    std::fs::set_permissions(path, perms)
}

fn severity_label(severity: izel_diagnostics::Severity) -> &'static str {
    match severity {
        izel_diagnostics::Severity::Bug => "bug",
        izel_diagnostics::Severity::Error => "error",
        izel_diagnostics::Severity::Warning => "warning",
        izel_diagnostics::Severity::Note => "note",
        izel_diagnostics::Severity::Help => "help",
    }
}

#[cfg(test)]
fn format_lint_diagnostic(d: &izel_diagnostics::Diagnostic, json_mode: bool) -> String {
    format_lint_diagnostic_with_file(d, json_mode, None)
}

fn format_lint_diagnostic_with_file(
    d: &izel_diagnostics::Diagnostic,
    json_mode: bool,
    file: Option<&str>,
) -> String {
    let sev = severity_label(d.severity);
    if json_mode {
        let code = izel_diagnostics::resolved_code(d);
        let span_json = match d.labels.first() {
            Some(l) => format!("{{\"start\":{},\"end\":{}}}", l.range.start, l.range.end),
            None => "null".to_string(),
        };
        let file_json = match file {
            Some(path) => format!(",\"file\":\"{}\"", json_escape(path)),
            None => String::new(),
        };
        format!(
            "{{\"severity\":\"{}\",\"code\":\"{}\",\"message\":\"{}\"{},\"span\":{}}}",
            sev,
            json_escape(code),
            json_escape(&d.message),
            file_json,
            span_json
        )
    } else {
        match &d.code {
            Some(code) => format!("{}[{}]: {}", sev, code, d.message),
            None => format!("{}: {}", sev, d.message),
        }
    }
}

fn non_empty_utf8_path(p: &std::path::Path) -> Option<&str> {
    let s = p.to_str()?;
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn read_loaded_sources<T: Clone>(lock: &std::sync::RwLock<T>) -> T {
    match lock.read() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

fn resolve_diagnostic_file<'a>(
    source_map: &'a izel_span::SourceMap,
    source_id: izel_span::SourceId,
    fallback: &'a str,
) -> &'a str {
    source_map
        .get_file(source_id)
        .map(|f| f.name.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback)
}

fn require_cached_ast<T>(opt: Option<T>, label: &str, key: &str) -> anyhow::Result<T> {
    opt.ok_or_else(|| anyhow::anyhow!("Missing cached {} for '{}'", label, key))
}

fn anchor_diagnostic_to_file(
    mut diag: izel_diagnostics::Diagnostic,
    file_id: izel_span::SourceId,
) -> izel_diagnostics::Diagnostic {
    if diag.labels.is_empty() {
        diag.labels.push(izel_diagnostics::primary_label(
            izel_span::Span::new(izel_span::BytePos(0), izel_span::BytePos(0), file_id),
            "in drawn module",
        ));
    } else {
        for label in &mut diag.labels {
            if label.file_id == izel_span::SourceId(0) {
                label.file_id = file_id;
            }
        }
    }
    diag
}

fn find_first_error_span(node: &izel_parser::cst::SyntaxNode) -> Option<izel_span::Span> {
    if node.kind == izel_parser::cst::NodeKind::Error {
        return Some(node.span());
    }
    for child in &node.children {
        if let izel_parser::cst::SyntaxElement::Node(n) = child {
            if let Some(span) = find_first_error_span(n) {
                return Some(span);
            }
        }
    }
    None
}

fn build_diagnostic_source_map(
    input_path: &std::path::Path,
    source: &str,
    loaded_sources: &[(u32, std::path::PathBuf, String)],
) -> izel_span::SourceMap {
    let mut source_map = izel_span::SourceMap::default();
    source_map.add(input_path.to_string_lossy().to_string(), source.to_string());
    let mut sorted = loaded_sources.to_vec();
    sorted.sort_by_key(|(id, _, _)| *id);
    for (id, path, src) in sorted {
        if id == 0 || source_map.get_file(izel_span::SourceId(id)).is_some() {
            continue;
        }
        while source_map.get_file(izel_span::SourceId(id - 1)).is_none() {
            source_map.add(String::new(), String::new());
        }
        source_map.add(path.to_string_lossy().to_string(), src);
    }
    source_map
}

#[cfg(test)]
mod tests {
    use super::print_cst;
    use izel_lexer::{Token, TokenKind};
    use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
    use izel_span::Span;

    #[test]
    fn find_first_error_span_finds_nested_or_returns_none() {
        use super::find_first_error_span;
        let clean = SyntaxNode::new(NodeKind::SourceFile, vec![]);
        assert!(find_first_error_span(&clean).is_none());

        let tok = Token {
            kind: TokenKind::Ident,
            span: Span::new(
                izel_span::BytePos(3),
                izel_span::BytePos(6),
                izel_span::SourceId(1),
            ),
        };
        let err_node = SyntaxNode::new(NodeKind::Error, vec![SyntaxElement::Token(tok)]);
        let wrapper = SyntaxNode::new(NodeKind::SourceFile, vec![SyntaxElement::Node(err_node)]);
        let found = find_first_error_span(&wrapper).expect("expected error span");
        assert_eq!(found.lo.0, 3);
        assert_eq!(found.hi.0, 6);

        let unlabelled = super::anchor_diagnostic_to_file(
            izel_diagnostics::error_with_code("E301", "oops"),
            izel_span::SourceId(7),
        );
        assert_eq!(unlabelled.labels.len(), 1);
        assert_eq!(unlabelled.labels[0].file_id, izel_span::SourceId(7));

        let labelled = super::anchor_diagnostic_to_file(
            izel_diagnostics::error_with_code("E301", "oops").with_label(
                izel_diagnostics::primary_label(
                    Span::new(
                        izel_span::BytePos(1),
                        izel_span::BytePos(2),
                        izel_span::SourceId(0),
                    ),
                    "here",
                ),
            ),
            izel_span::SourceId(9),
        );
        assert_eq!(labelled.labels[0].file_id, izel_span::SourceId(9));
    }

    #[test]
    fn emit_output_prints_plain_content_when_no_banner_or_output() {
        use super::*;
        let opts = SessionOptions::parse_from(["izelc"]);
        let session = Session::new(opts);
        emit_output(&session, "plain", None).unwrap();
    }

    #[test]
    fn print_cst_handles_node_and_token_variants() {
        let leaf = SyntaxElement::Token(Token::new(TokenKind::Ident, Span::dummy()));
        let node = SyntaxElement::Node(SyntaxNode::new(NodeKind::Ident, vec![leaf.clone()]));

        print_cst(&node, 0);
        print_cst(&leaf, 1);
    }

    #[test]
    fn test_v0292_driver_incremental_helpers_and_json_escape() {
        use clap::Parser;
        use std::path::Path;
        let opts = crate::SessionOptions::parse_from(["izelc", "sample.iz"]);
        let sess = crate::Session::new(opts);
        assert_eq!(crate::incremental_emit_label(&sess, Some("obj")), None);

        let inc_opts = crate::SessionOptions::parse_from(["izelc", "--incremental", "sample.iz"]);
        let inc_sess = crate::Session::new(inc_opts);
        assert_eq!(
            crate::incremental_emit_label(&inc_sess, Some("obj")),
            Some("obj")
        );
        assert_eq!(
            crate::incremental_emit_label(&inc_sess, Some("asm")),
            Some("asm")
        );
        assert_eq!(
            crate::incremental_emit_label(&inc_sess, Some("bin")),
            Some("bin")
        );
        assert_eq!(
            crate::incremental_emit_label(&inc_sess, Some("mir")),
            Some("mir")
        );
        assert_eq!(
            crate::incremental_emit_label(&inc_sess, Some("llvm-ir")),
            Some("llvm")
        );
        assert_eq!(crate::incremental_emit_label(&inc_sess, None), Some("llvm"));
        assert_eq!(
            crate::incremental_emit_label(&inc_sess, Some("unknown")),
            None
        );

        let out_opts = crate::SessionOptions::parse_from([
            "izelc",
            "--incremental",
            "-o",
            "/tmp/out_bin",
            "sample.iz",
        ]);
        let out_sess = crate::Session::new(out_opts);
        assert_eq!(crate::incremental_emit_label(&out_sess, None), Some("bin"));

        let inp = Path::new("/tmp/sample.iz");
        assert_eq!(
            crate::incremental_output_path(&inc_sess, inp, "obj"),
            Some(std::path::PathBuf::from("/tmp/sample.o"))
        );
        assert_eq!(
            crate::incremental_output_path(&inc_sess, inp, "asm"),
            Some(std::path::PathBuf::from("/tmp/sample.s"))
        );
        assert_eq!(
            crate::incremental_output_path(&inc_sess, inp, "bin"),
            Some(std::path::PathBuf::from("/tmp/sample"))
        );
        assert_eq!(crate::incremental_output_path(&inc_sess, inp, "mir"), None);
        assert_eq!(
            crate::incremental_output_path(&inc_sess, inp, "other"),
            None
        );

        let esc = crate::json_escape("\\\"\n\r\t\x01ok");
        assert_eq!(esc, "\\\\\\\"\\n\\r\\t\\u0001ok");

        assert_eq!(crate::sanitize_finite(42.5), 42.5);
        assert_eq!(crate::sanitize_finite(f64::NAN), 0.0);
        assert_eq!(crate::sanitize_finite(f64::INFINITY), 0.0);

        // incremental_emit_label returns None for run/test/bench even with incremental=true
        for flag in ["--run", "--test", "--bench"] {
            let opts = izel_session::SessionOptions::parse_from([
                "izelc",
                "--incremental",
                flag,
                "sample.iz",
            ]);
            let s = izel_session::Session::new(opts);
            assert_eq!(crate::incremental_emit_label(&s, None), None);
        }

        // restore_cached_artifact with empty parent (bare relative filename) and no parent ("")
        assert!(crate::restore_cached_artifact(std::path::Path::new(""), b"x", false).is_err());
        let orig = std::env::current_dir().unwrap();
        let tmp = std::env::temp_dir().join(format!("izel_drv_restore_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::env::set_current_dir(&tmp).unwrap();
        crate::restore_cached_artifact(std::path::Path::new("bare.out"), b"hi", false).unwrap();
        assert_eq!(std::fs::read(tmp.join("bare.out")).unwrap(), b"hi");
        std::env::set_current_dir(&orig).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        // Wave 5D-1: cover emit_output(None banner), incremental_emit_label, incremental_output_path,
        // sanitize_finite(NaN/Inf), json_escape (all escape chars + control char), print_cst
        let mk_opts = |inc: bool| {
            let mut o = izel_session::SessionOptions::parse_from(["izelc", "demo.iz"]);
            o.incremental = inc;
            o
        };
        let sess_plain = izel_session::Session::new(mk_opts(false));
        crate::emit_output(&sess_plain, "hello", None).unwrap();

        let sess_inc = izel_session::Session::new(mk_opts(true));
        assert_eq!(
            crate::incremental_emit_label(&sess_inc, Some("asm")),
            Some("asm")
        );
        assert_eq!(
            crate::incremental_emit_label(&sess_inc, Some("mir")),
            Some("mir")
        );
        assert_eq!(
            crate::incremental_emit_label(&sess_inc, Some("unknown")),
            None
        );
        let inp = std::path::Path::new("demo.iz");
        assert!(crate::incremental_output_path(&sess_inc, inp, "obj").is_some());
        assert!(crate::incremental_output_path(&sess_inc, inp, "asm").is_some());
        assert!(crate::incremental_output_path(&sess_inc, inp, "bin").is_some());
        assert!(crate::incremental_output_path(&sess_inc, inp, "other").is_none());

        let mut opts_out = mk_opts(true);
        opts_out.output = Some(std::path::PathBuf::from("out_bin"));
        let sess_out = izel_session::Session::new(opts_out);
        assert_eq!(crate::incremental_emit_label(&sess_out, None), Some("bin"));

        for flag in ["run", "test", "bench"] {
            let mut o = mk_opts(true);
            match flag {
                "run" => o.run = true,
                "test" => o.test = true,
                _ => o.bench = true,
            }
            let s = izel_session::Session::new(o);
            assert_eq!(crate::incremental_emit_label(&s, Some("obj")), None);
        }

        assert_eq!(crate::sanitize_finite(f64::NAN), 0.0);
        assert_eq!(crate::sanitize_finite(f64::INFINITY), 0.0);
        assert_eq!(crate::sanitize_finite(3.5), 3.5);
        assert_eq!(
            crate::json_escape("\\\"\n\r\t\x07a"),
            "\\\\\\\"\\n\\r\\t\\u0007a"
        );

        let tok = izel_lexer::Token {
            kind: izel_lexer::TokenKind::Ident,
            span: izel_span::Span::new(
                izel_span::BytePos(0),
                izel_span::BytePos(1),
                izel_span::SourceId(0),
            ),
        };
        crate::print_cst(&izel_parser::cst::SyntaxElement::Token(tok), 0);
    }

    #[test]
    fn wave9_driver_incremental_errors_and_quiet_logs() {
        let tmp = std::env::temp_dir().join(format!("izel_driver_w9_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // L104: IncrementalCache rooted at a regular file so store() returns Err
        let blocker_file = tmp.join("not_a_dir");
        std::fs::write(&blocker_file, b"x").unwrap();
        let bad_cache = izel_query::IncrementalCache::new(blocker_file);
        let inc_state = Some((
            bad_cache,
            "0123456789abcdef0123456789abcdef".to_string(),
            "ir",
        ));
        crate::store_incremental_bytes(&inc_state, b"hello", false);

        // L116-119: store_incremental_file on a nonexistent path
        crate::store_incremental_file(&inc_state, &tmp.join("does_not_exist.ir"), false);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wave10_driver_unit_restore_and_emit_branches() {
        use super::*;
        let opts = SessionOptions::parse_from(["izelc"]);
        let session = Session::new(opts);
        emit_output(&session, "hello", None).unwrap();
        emit_output(&session, "hello", Some("BANNER")).unwrap();

        let dir = std::env::temp_dir().join(format!("izel_w10_drv_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out_file = dir.join("emit.txt");
        let opts_out = SessionOptions::parse_from(["izelc", "-o", out_file.to_str().unwrap()]);
        let session_out = Session::new(opts_out);
        emit_output(&session_out, "hello", None).unwrap();

        let bin_path = dir.join("sub").join("out.bin");
        restore_cached_artifact(&bin_path, b"#!/bin/sh\n", true).unwrap();
        assert!(bin_path.exists());
        // Wave 11: hit emit_output write error (L9), restore_cached_artifact errors (L79, L86, L88),
        // format_lint_warning None (L394), and non_empty_utf8_path non-UTF8 (L672)
        let opts_dir = SessionOptions::parse_from(["izelc", "-o", dir.to_str().unwrap()]);
        let session_dir = Session::new(opts_dir);
        assert!(emit_output(&session_dir, "hello", None).is_err());

        let blocker = dir.join("blocker_file");
        std::fs::write(&blocker, b"x").unwrap();
        assert!(restore_cached_artifact(&blocker.join("child.bin"), b"x", false).is_err());

        #[cfg(unix)]
        {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;
            FORCE_DRV_PERM_FAIL.with(|c| c.set(1));
            assert!(restore_cached_artifact(&dir.join("p1.bin"), b"x", true).is_err());
            FORCE_DRV_PERM_FAIL.with(|c| c.set(2));
            assert!(restore_cached_artifact(&dir.join("p2.bin"), b"x", true).is_err());
            let bad_path = std::path::Path::new(OsStr::from_bytes(b"bad\xffpath"));
            assert_eq!(non_empty_utf8_path(bad_path), None);
            assert_eq!(non_empty_utf8_path(std::path::Path::new("")), None);
        }

        let no_code_diag = izel_diagnostics::Diagnostic::warning().with_message("plain warning");
        assert_eq!(
            format_lint_diagnostic(&no_code_diag, false),
            "warning: plain warning"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_w11d_driver_helper_all_arms() {
        use super::{
            format_lint_diagnostic, non_empty_utf8_path, store_incremental_bytes,
            store_incremental_file,
        };
        let dir = std::env::temp_dir().join(format!(
            "izel_drv_w11d_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // format_lint_warning both Some and None
        let with_code = izel_diagnostics::Diagnostic::warning()
            .with_code("W001")
            .with_message("coded");
        assert_eq!(
            format_lint_diagnostic(&with_code, false),
            "warning[W001]: coded"
        );
        let no_code = izel_diagnostics::Diagnostic::warning().with_message("plain");
        assert_eq!(format_lint_diagnostic(&no_code, false), "warning: plain");

        // non_empty_utf8_path: valid non-empty, empty, and non-UTF8
        assert_eq!(
            non_empty_utf8_path(std::path::Path::new("ok.iz")),
            Some("ok.iz")
        );
        assert_eq!(non_empty_utf8_path(std::path::Path::new("")), None);
        #[cfg(unix)]
        {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;
            let bad = std::path::Path::new(OsStr::from_bytes(b"bad\xff"));
            assert_eq!(non_empty_utf8_path(bad), None);
        }

        // store_incremental_bytes & store_incremental_file: None, Ok, and Err
        store_incremental_bytes(&None, b"abc", false);
        store_incremental_file(&None, &dir.join("any.txt"), false);

        let ok_cache = izel_query::IncrementalCache::new(dir.join("cache_ok"));
        let ok_state = Some((ok_cache, "0123456789abcdef".repeat(4), "mir"));
        let sample_file = dir.join("sample.txt");
        std::fs::write(&sample_file, b"hello").unwrap();
        store_incremental_bytes(&ok_state, b"hello", false);
        store_incremental_bytes(&ok_state, b"hello", true);
        store_incremental_file(&ok_state, &sample_file, false);
        store_incremental_file(&ok_state, &dir.join("does_not_exist.txt"), false);

        let bad_root = dir.join("file_not_dir");
        std::fs::write(&bad_root, b"x").unwrap();
        let bad_cache = izel_query::IncrementalCache::new(bad_root);
        let bad_state = Some((bad_cache, "0123456789abcdef".to_string(), "mir"));
        store_incremental_bytes(&bad_state, b"hello", false);

        assert_eq!(
            super::json_escape("a\\b\"c\nd\re\tf\x00\x1fg"),
            r#"a\\b\"c\nd\re\tf\u0000\u001fg"#
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0520_format_lint_diagnostic_json() {
        let d = izel_diagnostics::Diagnostic::warning()
            .with_message(r#"unused binding "x""#)
            .with_code("L001");
        let j = super::format_lint_diagnostic(&d, true);
        assert_eq!(
            j,
            r#"{"severity":"warning","code":"L001","message":"unused binding \"x\"","span":null}"#
        );
        let h = super::format_lint_diagnostic(&d, false);
        assert_eq!(h, r#"warning[L001]: unused binding "x""#);
        assert_eq!(
            super::severity_label(izel_diagnostics::Severity::Bug),
            "bug"
        );
        assert_eq!(
            super::severity_label(izel_diagnostics::Severity::Error),
            "error"
        );
        assert_eq!(
            super::severity_label(izel_diagnostics::Severity::Note),
            "note"
        );
        assert_eq!(
            super::severity_label(izel_diagnostics::Severity::Help),
            "help"
        );
        let err_d = izel_diagnostics::Diagnostic::error()
            .with_code("L002")
            .with_message("lint err");
        assert_eq!(
            super::format_lint_diagnostic(&err_d, true),
            r#"{"severity":"error","code":"L002","message":"lint err","span":null}"#
        );
    }

    #[test]
    fn test_v0540_emit_output_quiet_and_lint_json_span() {
        use clap::Parser;
        let out = std::env::temp_dir().join("izel_v0540_emit_quiet.txt");
        let _ = std::fs::remove_file(&out);
        let opts_file = super::SessionOptions::parse_from(["izelc", "-o", out.to_str().unwrap()]);
        let sess_file = super::Session::new(opts_file);
        super::emit_output(&sess_file, "", None).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "");
        let opts_bj = super::SessionOptions::parse_from([
            "izelc",
            "--bench-json",
            "-o",
            out.to_str().unwrap(),
        ]);
        let sess_bj = super::Session::new(opts_bj);
        super::emit_output(&sess_bj, "{}", Some("Bench")).unwrap();
        let _ = std::fs::remove_file(&out);

        let sess_stdout = super::Session::new(super::SessionOptions::parse_from(["izelc"]));
        super::emit_output(&sess_stdout, "", None).unwrap();

        let d_span = izel_diagnostics::Diagnostic::warning()
            .with_code("W001")
            .with_message("msg")
            .with_labels(vec![izel_diagnostics::Label::primary(
                izel_span::SourceId(0),
                2..5,
            )]);
        let with_span = super::format_lint_diagnostic(&d_span, true);
        assert!(with_span.contains(r#""span":{"start":2,"end":5}"#));
        let d_none = izel_diagnostics::Diagnostic::warning()
            .with_code("W002")
            .with_message("msg");
        let no_span = super::format_lint_diagnostic(&d_none, true);
        assert!(no_span.contains(r#""span":null"#));

        let sm = super::build_diagnostic_source_map(
            std::path::Path::new("main.iz"),
            "forge main() {}",
            &[
                (
                    2,
                    std::path::PathBuf::from("b.iz"),
                    "forge b() {}".to_string(),
                ),
                (
                    1,
                    std::path::PathBuf::from("a.iz"),
                    "forge a() {}".to_string(),
                ),
            ],
        );
        assert_eq!(sm.get_file(izel_span::SourceId(0)).unwrap().name, "main.iz");
        assert_eq!(sm.get_file(izel_span::SourceId(1)).unwrap().name, "a.iz");
        assert_eq!(sm.get_file(izel_span::SourceId(2)).unwrap().name, "b.iz");
        let sm_gap = super::build_diagnostic_source_map(
            std::path::Path::new("main.iz"),
            "forge main() {}",
            &[(
                2,
                std::path::PathBuf::from("c.iz"),
                "forge c() {}".to_string(),
            )],
        );
        assert_eq!(
            sm_gap.get_file(izel_span::SourceId(2)).unwrap().name,
            "c.iz"
        );
    }

    #[test]
    fn test_v0840_read_loaded_sources_recovers_from_poisoned_lock() {
        let lock = std::sync::Arc::new(std::sync::RwLock::new(vec![(
            1u32,
            std::path::PathBuf::from("a.iz"),
            "forge main() {}".to_string(),
        )]));
        assert_eq!(super::read_loaded_sources(&lock).len(), 1);
        let lock_clone = std::sync::Arc::clone(&lock);
        let _ = std::thread::spawn(move || {
            let _guard = lock_clone.write().unwrap();
            panic!("intentional poison");
        })
        .join();
        let recovered = super::read_loaded_sources(&lock);
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].1, std::path::PathBuf::from("a.iz"));
    }

    #[test]
    fn test_v01020_resolve_diagnostic_file() {
        let sm = super::build_diagnostic_source_map(
            std::path::Path::new("main.iz"),
            "forge main() {}",
            &[(
                1,
                std::path::PathBuf::from("mod_a.iz"),
                "forge a() {}".to_string(),
            )],
        );
        assert_eq!(
            super::resolve_diagnostic_file(&sm, izel_span::SourceId(1), "fallback.iz"),
            "mod_a.iz"
        );
        assert_eq!(
            super::resolve_diagnostic_file(&sm, izel_span::SourceId(99), "fallback.iz"),
            "fallback.iz"
        );
    }

    #[test]
    fn test_v0840_build_diagnostic_source_map_skips_zero_and_duplicates() {
        let sm = super::build_diagnostic_source_map(
            std::path::Path::new("root.iz"),
            "forge main() {}",
            &[
                (
                    0,
                    std::path::PathBuf::from("dup_root.iz"),
                    "bad".to_string(),
                ),
                (
                    1,
                    std::path::PathBuf::from("a.iz"),
                    "forge a() {}".to_string(),
                ),
                (1, std::path::PathBuf::from("dup_a.iz"), "dup".to_string()),
            ],
        );
        assert_eq!(sm.get_file(izel_span::SourceId(0)).unwrap().name, "root.iz");
        assert_eq!(sm.get_file(izel_span::SourceId(1)).unwrap().name, "a.iz");
        assert!(sm.get_file(izel_span::SourceId(2)).is_none());
    }
}

#[cfg(test)]
mod v0870_temp_obj_tests {
    use super::TempObjGuard;

    #[test]
    fn test_v0870_temp_obj_guard_exclusive_retry_drop_and_error() {
        let dir = std::env::temp_dir().join(format!("izel_v0870_guard_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let counter = std::sync::atomic::AtomicU64::new(0);
        let pre = dir.join(format!("izel_tmp_{}_0.o", std::process::id()));
        std::fs::write(&pre, b"existing").unwrap();

        let created_path = {
            let guard = TempObjGuard::create_in(&dir, &counter).unwrap();
            assert_ne!(guard.path(), pre.as_path());
            assert!(guard.path().exists());
            guard.path().to_path_buf()
        };
        assert!(!created_path.exists());
        assert_eq!(std::fs::read(&pre).unwrap(), b"existing");

        let missing = dir.join("nonexistent_subdir");
        assert!(TempObjGuard::create_in(&missing, &counter).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0900_temp_obj_guard_exhaustion() {
        let dir = std::env::temp_dir().join(format!("izel_v0900_drv_tmp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pid = std::process::id();
        std::fs::write(dir.join(format!("izel_tmp_{}_0.o", pid)), b"x").unwrap();
        let counter = std::sync::atomic::AtomicU64::new(0);
        let err = TempObjGuard::create_in_with_limit(&dir, &counter, 1)
            .err()
            .expect("exhaustion");
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0960_emit_output_quiet_empty_banner() {
        use super::*;
        let opts = SessionOptions::parse_from(["izelc", "--quiet"]);
        let session = Session::new(opts);
        emit_output(&session, "", Some("AST")).unwrap();
    }

    #[test]
    fn test_v0970_emit_output_parent_edges() {
        use super::*;
        let tmp = std::env::temp_dir().join(format!("izel_v0970_emit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // Nested nonexistent parent -> create_dir_all succeeds
        let nested = tmp.join("sub").join("dir").join("out.ll");
        let opts = SessionOptions::parse_from(["izelc", "--quiet", "-o", nested.to_str().unwrap()]);
        emit_output(&Session::new(opts), "ok", Some("LLVM IR")).unwrap();
        assert_eq!(std::fs::read_to_string(&nested).unwrap(), "ok");

        // Parent is a regular file -> create_dir_all fails
        let blocker = tmp.join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let bad_nested = blocker.join("child.ll");
        let opts_bad =
            SessionOptions::parse_from(["izelc", "--quiet", "-o", bad_nested.to_str().unwrap()]);
        assert!(emit_output(&Session::new(opts_bad), "ok", None).is_err());

        // Root path ("/") -> output_path.parent() is None
        let opts_root = SessionOptions::parse_from(["izelc", "--quiet", "-o", "/"]);
        assert!(emit_output(&Session::new(opts_root), "ok", None).is_err());

        // Bare filename ("izel_v0970_bare.tmp") -> parent() is Some("")
        let orig = std::env::current_dir().unwrap();
        std::env::set_current_dir(&tmp).unwrap();
        let opts_bare = SessionOptions::parse_from(["izelc", "--quiet", "-o", "bare.ll"]);
        let res = emit_output(&Session::new(opts_bare), "bare", None);
        let _ = std::env::set_current_dir(&orig);
        res.unwrap();
        assert_eq!(
            std::fs::read_to_string(tmp.join("bare.ll")).unwrap(),
            "bare"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v01010_format_lint_diagnostic_with_file_includes_file_field() {
        let diag = izel_diagnostics::Diagnostic::error()
            .with_code("E0001")
            .with_message("type mismatch");
        let json = super::format_lint_diagnostic_with_file(&diag, true, Some("src/main.iz"));
        assert!(json.contains("\"file\":\"src/main.iz\""), "got: {json}");
        let text = super::format_lint_diagnostic_with_file(&diag, false, Some("src/main.iz"));
        assert_eq!(text, "error[E0001]: type mismatch");
    }

    #[test]
    fn test_v01080_anchor_diagnostic_preserves_nonzero_source_id() {
        let diag = izel_diagnostics::Diagnostic::error()
            .with_message("cross-module error")
            .with_label(izel_diagnostics::primary_label(
                izel_span::Span::new(
                    izel_span::BytePos(0),
                    izel_span::BytePos(1),
                    izel_span::SourceId(0),
                ),
                "primary",
            ))
            .with_label(izel_diagnostics::secondary_label(
                izel_span::Span::new(
                    izel_span::BytePos(2),
                    izel_span::BytePos(3),
                    izel_span::SourceId(5),
                ),
                "other module",
            ));
        let anchored = super::anchor_diagnostic_to_file(diag, izel_span::SourceId(2));
        assert_eq!(anchored.labels[0].file_id, izel_span::SourceId(2));
        assert_eq!(anchored.labels[1].file_id, izel_span::SourceId(5));
    }

    #[test]
    fn test_v01130_require_cached_ast_some_and_none() {
        assert_eq!(super::require_cached_ast(Some(7), "AST", "m").unwrap(), 7);
        let err = super::require_cached_ast::<i32>(None, "module AST", "missing.iz").unwrap_err();
        assert!(err
            .to_string()
            .contains("Missing cached module AST for 'missing.iz'"));
    }
}
