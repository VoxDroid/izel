use izel_lexer::{Lexer, Token, TokenKind};
use izel_parser::{
    cst::{NodeKind, SyntaxElement, SyntaxNode},
    Parser,
};
use izel_resolve::{DefId, Resolver, Scope};
use izel_span::{BytePos, SourceId, Span};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn parse_source(source: &str) -> SyntaxNode {
    let mut lexer = Lexer::new(source, SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let token = lexer.next_token();
        if token.kind == TokenKind::Eof {
            break;
        }
        tokens.push(token);
    }

    let mut parser = Parser::new(tokens, source.to_string());
    parser.parse_source_file()
}

fn new_temp_dir(prefix: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after unix epoch")
        .as_nanos();
    path.push(format!("{}_{}_{}", prefix, std::process::id(), nanos));
    fs::create_dir_all(&path).expect("temp dir should be created");
    path
}

#[test]
fn scope_define_and_resolve_through_parent_chain() {
    let root = Arc::new(Scope::new(None));
    let span = Span::new(BytePos(0), BytePos(3), SourceId(0));
    root.define("abc".to_string(), span, DefId(10));

    let child = Scope::new(Some(root.clone()));
    let sym = child.resolve("abc").expect("parent symbol should resolve");

    assert_eq!(sym.name, "abc");
    assert_eq!(sym.def_id, DefId(10));
    assert_eq!(sym.span, span);
}

#[test]
fn scope_merge_copies_missing_symbols_only() {
    let left = Scope::new(None);
    let right = Scope::new(None);
    let a_span = Span::new(BytePos(0), BytePos(1), SourceId(0));
    let b_span = Span::new(BytePos(1), BytePos(2), SourceId(0));

    left.define("a".to_string(), a_span, DefId(1));
    right.define("a".to_string(), b_span, DefId(99));
    right.define("b".to_string(), b_span, DefId(2));

    left.merge_scope(&right);

    assert_eq!(left.resolve("a").unwrap().def_id, DefId(1));
    assert_eq!(left.resolve("b").unwrap().def_id, DefId(2));
}

#[test]
fn resolver_next_id_and_module_resolver_path_are_consistent() {
    let resolver = Resolver::new(Some(PathBuf::from("examples")));
    assert_eq!(resolver.next_id(), DefId(1));
    assert_eq!(resolver.next_id(), DefId(2));

    let sub = resolver
        .create_module_resolver(Path::new("examples/main.iz"))
        .expect("module resolver should be created");
    assert_eq!(sub.base_path.as_deref(), Some(Path::new("examples")));
}

#[test]
fn resolver_create_module_resolver_handles_parentless_path() {
    let resolver = Resolver::new(Some(PathBuf::from("examples")));
    let sub = resolver
        .create_module_resolver(Path::new("main.iz"))
        .expect("module resolver should be created");
    assert_eq!(sub.base_path.as_deref(), Some(Path::new(".")));
}

#[test]
fn resolver_resolve_source_file_defines_symbols_and_restores_scope() {
    let base = new_temp_dir("izel_resolve_source_file");
    let source = r#"
shape Point { x: i32 }
scroll Color { Red, Blue }
type MaybeI32 = ?i32
forge run(a: i32) {
    let ~tmp = a
    let (lhs, rhs) = pair
    give tmp
}
ward Core {
    forge inner(v: i32) {
        let value = v
        give value
    }
}
dual Pair { left: i32, right: i32 }
impl Point {
    forge area(self) { give 0 }
}
draw missing/path::*;
"#;

    let cst = parse_source(source);
    let mut resolver = Resolver::new(Some(base.clone()));
    resolver.resolve_source_file(&cst, source);

    assert!(resolver.root_scope.resolve("Point").is_some());
    assert!(resolver.root_scope.resolve("Color").is_some());
    assert!(resolver.root_scope.resolve("MaybeI32").is_some());
    assert!(resolver.root_scope.resolve("run").is_some());

    let core = resolver
        .root_scope
        .resolve("Core")
        .expect("ward symbol should be present in root scope");
    assert!(core.is_module);
    assert!(core.module_scope.is_some());

    assert!(resolver.root_scope.resolve("missing").is_none());
    assert!(!resolver.def_ids.read().unwrap().is_empty());
    assert!(Arc::ptr_eq(&resolver.root_scope, &resolver.current_scope));

    fs::remove_dir_all(base).expect("temp dir should be removable");
}

#[test]
fn resolver_load_module_covers_base_path_and_cached_module_branches() {
    let base = new_temp_dir("izel_resolve_load_module");
    fs::write(
        base.join("pkg_mod.iz"),
        "shape Imported { x: i32 }\nforge helper() { give 0 }\n",
    )
    .expect("module file should be written");

    let mut resolver = Resolver::new(Some(base.clone()));
    assert!(resolver.load_module("missing_module").is_none());

    let loaded_scope = resolver
        .load_module("pkg_mod")
        .expect("existing module should load");
    assert!(loaded_scope.resolve("Imported").is_some());
    assert!(loaded_scope.resolve("helper").is_some());
    assert!(resolver.loaded_csts.read().unwrap().contains_key("pkg_mod"));

    let cached_scope = Arc::new(Scope::new(None));
    let cached_span = Span::new(BytePos(10), BytePos(16), SourceId(0));
    resolver.root_scope.define_module(
        "cached".to_string(),
        cached_span,
        DefId(77),
        cached_scope.clone(),
    );
    let cached_loaded = resolver
        .load_module("cached")
        .expect("cached module should resolve without loading from disk");
    assert!(Arc::ptr_eq(&cached_loaded, &cached_scope));

    let mut no_base = Resolver::new(None);
    assert!(no_base.load_module("pkg_mod").is_none());

    fs::remove_dir_all(base).expect("temp dir should be removable");
}

#[test]
fn resolver_manual_cst_paths_cover_impl_let_draw_and_default_branches() {
    fn span(lo: u32, hi: u32) -> Span {
        Span::new(BytePos(lo), BytePos(hi), SourceId(0))
    }

    fn tok(kind: TokenKind, lo: u32, hi: u32) -> SyntaxElement {
        SyntaxElement::Token(Token::new(kind, span(lo, hi)))
    }

    let mut resolver = Resolver::default();

    // Hit load_module branch where a local symbol exists but is not a module.
    let name_span = span(0, 1);
    resolver
        .root_scope
        .define("n".to_string(), name_span, DefId(99));
    let base = new_temp_dir("izel_resolve_non_module_local");
    resolver.base_path = Some(base.clone());
    assert!(resolver.load_module("n").is_none());

    // Prepare an already-loaded module to cover draw traversal through an existing module symbol.
    let preloaded = Arc::new(Scope::new(None));
    preloaded.define("inner".to_string(), span(6, 7), DefId(200));
    resolver.current_scope.define_module(
        "m".to_string(),
        span(4, 5),
        DefId(199),
        preloaded.clone(),
    );

    let source = "i l n m";
    let impl_block = SyntaxNode::new(NodeKind::ImplBlock, vec![tok(TokenKind::Ident, 0, 1)]);
    let let_stmt = SyntaxNode::new(
        NodeKind::LetStmt,
        vec![tok(TokenKind::Let, 2, 3), tok(TokenKind::Ident, 4, 5)],
    );
    let draw_existing = SyntaxNode::new(
        NodeKind::DrawDecl,
        vec![
            tok(TokenKind::Ident, 6, 7),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ExprStmt,
                vec![tok(TokenKind::Ident, 0, 1)],
            )),
        ],
    );
    let draw_empty = SyntaxNode::new(NodeKind::DrawDecl, vec![]);
    let ward_missing_name = SyntaxNode::new(
        NodeKind::WardDecl,
        vec![
            tok(TokenKind::Ward, 8, 9),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ExprStmt,
                vec![tok(TokenKind::Ident, 0, 1)],
            )),
        ],
    );

    let root = SyntaxNode::new(
        NodeKind::SourceFile,
        vec![
            SyntaxElement::Node(impl_block),
            SyntaxElement::Node(let_stmt),
            SyntaxElement::Node(draw_existing),
            SyntaxElement::Node(draw_empty),
            SyntaxElement::Node(ward_missing_name),
        ],
    );

    resolver.resolve_source_file(&root, source);

    assert!(resolver.current_scope.resolve("n").is_some());
    assert!(resolver.current_scope.resolve("inner").is_some());

    fs::remove_dir_all(base).expect("temp dir should be removable");
}

#[test]
fn resolver_ignores_invalid_ident_spans_without_panicking() {
    let invalid_ident = Token::new(
        TokenKind::Ident,
        Span::new(BytePos(99), BytePos(120), SourceId(0)),
    );
    let root = SyntaxNode::new(
        NodeKind::SourceFile,
        vec![SyntaxElement::Token(invalid_ident)],
    );
    let mut resolver = Resolver::default();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        resolver.resolve_source_file(&root, "abc");
    }));

    assert!(result.is_ok());
}

#[test]
fn resolver_covers_tilde_reassignment_leaf_module_and_invalid_spans() {
    use izel_lexer::{Token, TokenKind};
    use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
    use izel_span::{BytePos, SourceId, Span};
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("izel_resolve_leaf_{nonce}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("leaf.iz"), "forge leaf_fn() -> i32 { give 1 }\n").unwrap();

    let mut resolver = Resolver::new(Some(dir.clone()));
    assert!(resolver.load_module("leaf").is_some());

    // Tilde reassignment of existing binding
    let src = "forge f() { let x = 1; ~x = 2; }";
    let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let eof = tok.kind == TokenKind::Eof;
        tokens.push(tok);
        if eof {
            break;
        }
    }
    let mut parser = izel_parser::Parser::new(tokens, src.to_string());
    let cst = parser.parse_source_file();
    resolver.resolve_source_file(&cst, src);

    // Out-of-bounds ident spans across decl/stmt nodes
    let bad = Span::new(BytePos(900), BytePos(910), SourceId(0));
    let tok = |k| SyntaxElement::Token(Token::new(k, bad));
    let pat_node = SyntaxElement::Node(SyntaxNode::new(
        NodeKind::Pattern,
        vec![tok(TokenKind::Ident)],
    ));
    let cst_bad = SyntaxNode::new(
        NodeKind::SourceFile,
        vec![
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ImplBlock,
                vec![tok(TokenKind::Ident)],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::LetStmt,
                vec![tok(TokenKind::Let), tok(TokenKind::Ident)],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::LetStmt,
                vec![tok(TokenKind::Let), pat_node],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ShapeDecl,
                vec![tok(TokenKind::Shape), tok(TokenKind::Ident)],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ForgeDecl,
                vec![tok(TokenKind::Forge), tok(TokenKind::Ident)],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Param,
                vec![tok(TokenKind::Ident)],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::WardDecl,
                vec![tok(TokenKind::Ward), tok(TokenKind::Ident)],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::DrawDecl,
                vec![tok(TokenKind::Draw), tok(TokenKind::Ident)],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::LetStmt,
                vec![
                    SyntaxElement::Token(izel_lexer::Token {
                        kind: TokenKind::Let,
                        span: Span::new(izel_span::BytePos(0), izel_span::BytePos(1), SourceId(0)),
                    }),
                    SyntaxElement::Token(izel_lexer::Token {
                        kind: TokenKind::Ident,
                        span: Span::new(izel_span::BytePos(0), izel_span::BytePos(1), SourceId(0)),
                    }),
                ],
            )),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::LetStmt,
                vec![
                    SyntaxElement::Token(izel_lexer::Token {
                        kind: TokenKind::Tilde,
                        span: Span::new(izel_span::BytePos(0), izel_span::BytePos(1), SourceId(0)),
                    }),
                    SyntaxElement::Token(izel_lexer::Token {
                        kind: TokenKind::Ident,
                        span: Span::new(izel_span::BytePos(0), izel_span::BytePos(1), SourceId(0)),
                    }),
                ],
            )),
        ],
    );
    resolver.resolve_source_file(&cst_bad, "x");

    // Module symbol without module_scope
    let id = resolver.next_id();
    resolver
        .current_scope
        .define("empty_mod".to_string(), Span::dummy(), id);
    if let Some(sym) = resolver
        .current_scope
        .symbols
        .write()
        .unwrap()
        .get_mut("empty_mod")
    {
        sym.is_module = true;
        sym.module_scope = None;
    }
    let draw_src = "draw empty_mod";
    let mut l2 = izel_lexer::Lexer::new(draw_src, SourceId(0));
    let mut t2 = Vec::new();
    loop {
        let tok = l2.next_token();
        let eof = tok.kind == TokenKind::Eof;
        t2.push(tok);
        if eof {
            break;
        }
    }
    let cst2 = izel_parser::Parser::new(t2, draw_src.to_string()).parse_source_file();
    resolver.resolve_source_file(&cst2, draw_src);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolver_zone_expr_ignores_invalid_ident_span_without_panicking() {
    let mut resolver = Resolver::new(None);
    let bad_span = Span::new(
        izel_span::BytePos(999),
        izel_span::BytePos(1005),
        SourceId(0),
    );
    let zone_node = SyntaxNode::new(
        NodeKind::ZoneExpr,
        vec![SyntaxElement::Token(Token {
            kind: TokenKind::Ident,
            span: bad_span,
        })],
    );
    let root = SyntaxNode::new(NodeKind::SourceFile, vec![SyntaxElement::Node(zone_node)]);
    resolver.resolve_source_file(&root, "");
}

#[test]
fn resolver_resolves_bind_expr_params() {
    let source = "forge main() { let f = bind |x, y| x + y; }";
    let root = parse_source(source);
    let mut resolver = Resolver::new(None);
    resolver.resolve_source_file(&root, source);
    let def_ids = resolver.def_ids.read().unwrap();
    assert!(!def_ids.is_empty());
    drop(def_ids);

    // Cover out-of-bounds span in BindExpr parameter token
    let bad_bind = SyntaxNode::new(
        NodeKind::BindExpr,
        vec![
            SyntaxElement::Token(Token {
                kind: TokenKind::Bar,
                span: Span::dummy(),
            }),
            SyntaxElement::Token(Token {
                kind: TokenKind::Ident,
                span: Span::new(BytePos(999), BytePos(1005), SourceId(0)),
            }),
            SyntaxElement::Token(Token {
                kind: TokenKind::Bar,
                span: Span::dummy(),
            }),
        ],
    );
    let wrapper = SyntaxNode::new(NodeKind::SourceFile, vec![SyntaxElement::Node(bad_bind)]);
    resolver.resolve_source_file(&wrapper, source);
}

#[test]
fn resolve_std_module_path_checks_env_cwd_and_ancestors() {
    let root = new_temp_dir("izel_resolve_std_ancestors");
    let nested = root.join("apps/demo");
    let std_dir = root.join("std");
    let env_dir = root.join("custom_std");
    fs::create_dir_all(&nested).expect("nested dir should be created");
    fs::create_dir_all(&std_dir).expect("std dir should be created");
    fs::create_dir_all(&env_dir).expect("env std dir should be created");

    let anc_mod = std_dir.join("anc_only.iz");
    fs::write(
        &anc_mod,
        "forge anc_fn() -> int { give 1 }
",
    )
    .expect("anc std file");

    let env_mod = env_dir.join("env_only.iz");
    fs::write(
        &env_mod,
        "forge env_fn() -> int { give 2 }
",
    )
    .expect("env std file");

    // 1. Explicit IZEL_STD_PATH match
    let resolved_env =
        izel_resolve::resolve_std_module_path(&nested, "env_only", Some(env_dir.to_str().unwrap()));
    assert_eq!(resolved_env, env_mod);

    // 2. Ancestor workspace std/ fallback when env does not contain module
    let resolved_anc =
        izel_resolve::resolve_std_module_path(&nested, "anc_only", Some(env_dir.to_str().unwrap()));
    assert_eq!(resolved_anc, anc_mod);

    // 3. Full Resolver::load_module("std/anc_only") from nested subdirectory
    let mut resolver = Resolver::new(Some(nested.clone()));
    let loaded = resolver
        .load_module("std/anc_only")
        .expect("ancestor std module should load");
    assert!(loaded.resolve("anc_fn").is_some());

    // 4. Missing module falls back to ./std/<name>.iz and returns None from load_module
    let missing = izel_resolve::resolve_std_module_path(&nested, "no_such_std_mod", None);
    assert_eq!(missing, PathBuf::from("std/no_such_std_mod.iz"));
    assert!(resolver.load_module("std/no_such_std_mod").is_none());

    fs::remove_dir_all(root).expect("temp dir should be removable");
}

#[test]
fn test_v033_resolve_dep_module_path_and_env_fallback() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let uniq = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("izel_v033_dep_res_{}", uniq));
    let dep_dir = root.join("mylib");
    std::fs::create_dir_all(dep_dir.join("src")).unwrap();
    std::fs::write(
        dep_dir.join("src/lib.iz"),
        "open forge lib_fn() -> int { give 1 }
",
    )
    .unwrap();
    std::fs::write(
        dep_dir.join("src/math.iz"),
        "open forge add(a: int, b: int) -> int { give a + b }
",
    )
    .unwrap();

    assert!(izel_resolve::resolve_dep_module_path("mylib", None).is_none());
    let spec = format!("other=/nonexistent;mylib={};badentry", dep_dir.display());
    assert_eq!(
        izel_resolve::resolve_dep_module_path("mylib", Some(&spec)),
        Some(dep_dir.join("src/lib.iz"))
    );
    assert_eq!(
        izel_resolve::resolve_dep_module_path("mylib/math", Some(&spec)),
        Some(dep_dir.join("src/math.iz"))
    );
    assert!(izel_resolve::resolve_dep_module_path("mylib/missing", Some(&spec)).is_none());
    assert!(izel_resolve::resolve_dep_module_path("unknown", Some(&spec)).is_none());

    // Exercise load_module fallback via IZEL_DEP_PATHS
    let prev = std::env::var("IZEL_DEP_PATHS").ok();
    std::env::set_var("IZEL_DEP_PATHS", &spec);
    let mut resolver = izel_resolve::Resolver::new(Some(root.clone()));
    assert!(resolver.load_module("mylib/math").is_some());
    match prev {
        Some(v) => std::env::set_var("IZEL_DEP_PATHS", v),
        None => std::env::remove_var("IZEL_DEP_PATHS"),
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_v035_std_exe_discovery_and_dep_traversal_guard() {
    assert!(izel_resolve::resolve_dep_module_path("../escape", Some("a=/tmp")).is_none());
    assert!(izel_resolve::resolve_dep_module_path("pkg\\sub", Some("pkg=/tmp")).is_none());
    assert!(izel_resolve::resolve_dep_module_path("/abs/pkg", Some("pkg=/tmp")).is_none());

    let root = std::env::temp_dir().join(format!(
        "izel_v035_std_exe_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let bin_dir = root.join("bin");
    let std_dir = root.join("std");
    let work_dir = std::env::temp_dir().join(format!("izel_v035_work_{}", std::process::id()));
    std::fs::create_dir_all(&bin_dir).unwrap();
    std::fs::create_dir_all(&std_dir).unwrap();
    std::fs::create_dir_all(&work_dir).unwrap();
    let fake_exe = bin_dir.join("izelc");
    std::fs::write(&fake_exe, "").unwrap();
    let std_mod = std_dir.join("collections.iz");
    std::fs::write(&std_mod, "// std collections").unwrap();

    let found = izel_resolve::resolve_std_module_path_with_exe(
        &work_dir,
        "collections",
        None,
        Some(&fake_exe),
    );
    assert_eq!(found, bin_dir.join("../std/collections.iz"));

    let flat_std = bin_dir.join("std");
    std::fs::create_dir_all(&flat_std).unwrap();
    std::fs::write(flat_std.join("math.iz"), "// math").unwrap();
    let found_flat =
        izel_resolve::resolve_std_module_path_with_exe(&work_dir, "math", None, Some(&fake_exe));
    assert_eq!(found_flat, bin_dir.join("std/math.iz"));

    let missing = izel_resolve::resolve_std_module_path_with_exe(
        &work_dir,
        "nonexistent_v035",
        None,
        Some(&fake_exe),
    );
    assert_eq!(missing, std::path::PathBuf::from("std/nonexistent_v035.iz"));

    let missing_no_exe =
        izel_resolve::resolve_std_module_path_with_exe(&work_dir, "nonexistent_v035", None, None);
    assert_eq!(
        missing_no_exe,
        std::path::PathBuf::from("std/nonexistent_v035.iz")
    );

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_v0720_loaded_csts_by_path_preserves_same_basename_modules() {
    let base = std::env::temp_dir().join(format!("izel_resolve_v0720_{}", std::process::id()));
    let dir_a = base.join("a");
    let dir_b = base.join("b");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    let file_a = dir_a.join("helper.iz");
    let file_b = dir_b.join("helper.iz");
    std::fs::write(&file_a, "forge fa() -> int { give 1 }").unwrap();
    std::fs::write(&file_b, "forge fb() -> int { give 2 }").unwrap();

    let mut r = Resolver::new(Some(dir_a.clone()));
    assert!(r.load_module("helper").is_some());
    r.base_path = Some(dir_b.clone());
    assert!(r.load_module("helper").is_some());

    let map = r.loaded_csts_by_path.read().unwrap();
    assert_eq!(map.len(), 2);
    let paths = r.loaded_module_paths.read().unwrap();
    assert_eq!(paths.get("helper").map(|v| v.len()), Some(2));
    // Re-loading the same canonical file via a cache hit records a new alias without duplicating paths
    drop(paths);
    drop(map);
    assert!(r.load_module("./helper").is_some());
    assert!(r.load_module("./helper").is_some());
    let paths = r.loaded_module_paths.read().unwrap();
    assert_eq!(paths.get("./helper").map(|v| v.len()), Some(1));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn v0770_rlib_virtual_root_scope_draw() {
    use izel_resolve::{Resolver, Scope};
    use std::sync::Arc;
    let mut v_resolver = Resolver::new(Some(std::env::temp_dir()));
    let parent_scope = Arc::new(Scope::new(None));
    let virt_leaf_scope = Arc::new(Scope::new(None));
    let id1 = v_resolver.next_id();
    v_resolver.root_scope.define_module(
        "virt_pkg".to_string(),
        izel_span::Span::dummy(),
        id1,
        parent_scope,
    );
    let id2 = v_resolver.next_id();
    v_resolver.root_scope.define_module(
        "virt_pkg/leaf".to_string(),
        izel_span::Span::dummy(),
        id2,
        virt_leaf_scope,
    );
    let src = "draw virt_pkg::leaf;
";
    let mut lx = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lx.next_token();
        let eof = t.kind == izel_lexer::TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
    v_resolver.resolve_source_file(&cst, src);
    assert!(v_resolver.draw_target_paths.read().unwrap().is_empty());
}

#[test]
fn v0780_duplicate_draw_records_second_span_canonical_path() {
    let dir = std::env::temp_dir().join(format!("izel_v0780_dup_draw_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mod_file = dir.join("helper.iz");
    std::fs::write(&mod_file, "forge val() -> i32 { give 1 }\n").unwrap();
    let main_src = "draw helper\ndraw helper\nforge main() -> i32 { give val() }\n";
    let mut lx = izel_lexer::Lexer::new(main_src, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lx.next_token();
        let eof = t.kind == izel_lexer::TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    let cst = izel_parser::Parser::new(toks, main_src.to_string()).parse_source_file();
    let mut resolver = Resolver::new(Some(dir.clone()));
    resolver.resolve_source_file(&cst, main_src);
    let recorded = resolver.draw_target_paths.read().unwrap();
    assert_eq!(
        recorded.len(),
        2,
        "expected both draw spans recorded: {recorded:?}"
    );
    let canon = std::fs::canonicalize(&mod_file).unwrap();
    assert!(recorded.values().all(|p| p == &canon));
    let _ = std::fs::remove_dir_all(&dir);
}
