#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![allow(clippy::arc_with_non_send_sync)]
//! Name and scope resolution for Izel.

use izel_lexer::TokenKind;
use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
use izel_span::Span;
use rustc_hash::FxHashMap;
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, RwLock,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DefId(pub usize);

#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    pub span: Span,
    pub def_id: DefId,
    pub is_module: bool,
    pub module_scope: Option<Arc<Scope>>,
}

#[derive(Debug)]
pub struct Scope {
    pub symbols: RwLock<FxHashMap<String, Symbol>>,
    pub parent: Option<Arc<Scope>>,
}

impl Scope {
    pub fn new(parent: Option<Arc<Scope>>) -> Self {
        Self {
            symbols: RwLock::new(FxHashMap::default()),
            parent,
        }
    }

    pub fn define(&self, name: String, span: Span, def_id: DefId) {
        let symbol = Symbol {
            name: name.clone(),
            span,
            def_id,
            is_module: false,
            module_scope: None,
        };
        lock_write(&self.symbols).insert(name, symbol);
    }

    pub fn define_module(&self, name: String, span: Span, def_id: DefId, scope: Arc<Scope>) {
        let symbol = Symbol {
            name: name.clone(),
            span,
            def_id,
            is_module: true,
            module_scope: Some(scope),
        };
        lock_write(&self.symbols).insert(name, symbol);
    }

    pub fn resolve(&self, name: &str) -> Option<Symbol> {
        if let Some(symbol) = lock_read(&self.symbols).get(name) {
            return Some(symbol.clone());
        }
        if let Some(parent) = &self.parent {
            return parent.resolve(name);
        }
        None
    }

    pub fn resolve_local(&self, name: &str) -> Option<Symbol> {
        lock_read(&self.symbols).get(name).cloned()
    }

    pub fn merge_scope(&self, other: &Scope) {
        if std::ptr::eq(self, other) {
            return;
        }
        let mut symbols = lock_write(&self.symbols);
        for (name, sym) in lock_read(&other.symbols).iter() {
            if !symbols.contains_key(name) {
                symbols.insert(name.clone(), sym.clone());
            }
        }
    }
}

use std::path::Path;
use std::path::PathBuf;

pub struct Resolver {
    pub root_scope: Arc<Scope>,
    pub current_scope: Arc<Scope>,
    pub base_path: Option<PathBuf>,
    pub loaded_csts: Arc<RwLock<FxHashMap<String, (SyntaxNode, String)>>>,
    pub loaded_csts_by_path: Arc<RwLock<FxHashMap<PathBuf, (SyntaxNode, String)>>>,
    pub loaded_sources_by_id: Arc<RwLock<Vec<(u32, PathBuf, String)>>>,
    pub loaded_module_paths: Arc<RwLock<FxHashMap<String, Vec<PathBuf>>>>,
    pub draw_target_paths: Arc<RwLock<FxHashMap<Span, PathBuf>>>,
    pub def_ids: Arc<RwLock<FxHashMap<Span, DefId>>>,
    pub next_def_id: Arc<AtomicU32>,
    pub next_source_id: Arc<AtomicU32>,
    pub loading_modules: Arc<RwLock<HashSet<PathBuf>>>,
    pub loaded_modules: Arc<RwLock<FxHashMap<PathBuf, Arc<Scope>>>>,
}

impl Default for Resolver {
    fn default() -> Self {
        Self::new(None)
    }
}

fn lock_read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|e| e.into_inner())
}

fn lock_write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|e| e.into_inner())
}

fn remove_loading_module(set: &RwLock<HashSet<PathBuf>>, path: &Path) {
    lock_write(set).remove(path);
}

impl Resolver {
    pub fn new(base_path: Option<PathBuf>) -> Self {
        let root = Arc::new(Scope::new(None));
        Self {
            root_scope: root.clone(),
            current_scope: root,
            base_path,
            loaded_csts: Arc::new(RwLock::new(FxHashMap::default())),
            loaded_csts_by_path: Arc::new(RwLock::new(FxHashMap::default())),
            loaded_sources_by_id: Arc::new(RwLock::new(Vec::new())),
            loaded_module_paths: Arc::new(RwLock::new(FxHashMap::default())),
            draw_target_paths: Arc::new(RwLock::new(FxHashMap::default())),
            def_ids: Arc::new(RwLock::new(FxHashMap::default())),
            next_def_id: Arc::new(AtomicU32::new(1)),
            next_source_id: Arc::new(AtomicU32::new(0)),
            loading_modules: Arc::new(RwLock::new(HashSet::new())),
            loaded_modules: Arc::new(RwLock::new(FxHashMap::default())),
        }
    }

    pub fn create_module_resolver(&self, path: &Path) -> Option<Resolver> {
        // Load and parse other file
        // Create a resolver rooted at the module path context.
        let root = Arc::new(Scope::new(None));
        let resolver = Self {
            root_scope: root.clone(),
            current_scope: root,
            base_path: Some(match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
                _ => PathBuf::from("."),
            }),
            loaded_csts: self.loaded_csts.clone(),
            loaded_csts_by_path: self.loaded_csts_by_path.clone(),
            loaded_sources_by_id: self.loaded_sources_by_id.clone(),
            loaded_module_paths: self.loaded_module_paths.clone(),
            draw_target_paths: self.draw_target_paths.clone(),
            def_ids: Arc::clone(&self.def_ids),
            next_def_id: Arc::clone(&self.next_def_id),
            next_source_id: Arc::clone(&self.next_source_id),
            loading_modules: Arc::clone(&self.loading_modules),
            loaded_modules: Arc::clone(&self.loaded_modules),
        };
        Some(resolver)
    }

    pub fn load_module(&mut self, name: &str) -> Option<Arc<Scope>> {
        self.load_module_with_path(name).map(|(scope, _)| scope)
    }

    fn load_module_with_path(&mut self, name: &str) -> Option<(Arc<Scope>, Option<PathBuf>)> {
        let base = self.base_path.as_ref()?;
        let file_path = if let Some(stripped) = name.strip_prefix("std/") {
            let env_std = std::env::var("IZEL_STD_PATH").ok();
            resolve_std_module_path(base, stripped, env_std.as_deref())
        } else {
            let local = base.join(format!("{}.iz", name));
            if local.exists() {
                local
            } else {
                let env_deps = std::env::var("IZEL_DEP_PATHS").ok();
                resolve_dep_module_path(name, env_deps.as_deref()).unwrap_or(local)
            }
        };

        if !file_path.exists() {
            if let Some(sym) = self.root_scope.resolve_local(name) {
                if let Some(scope) = &sym.module_scope {
                    return Some((scope.clone(), None));
                }
            }
            return None;
        }

        struct LoadingModuleGuard {
            set: Arc<RwLock<HashSet<PathBuf>>>,
            path: PathBuf,
        }
        impl Drop for LoadingModuleGuard {
            fn drop(&mut self) {
                remove_loading_module(&self.set, &self.path);
            }
        }

        let canonical = std::fs::canonicalize(&file_path).unwrap_or(file_path.clone());
        if let Some(cached) = lock_read(&self.loaded_modules).get(&canonical).cloned() {
            self.record_module_path(name, &canonical);
            return Some((cached, Some(canonical)));
        }
        {
            let mut loading = lock_write(&self.loading_modules);
            if !loading.insert(canonical.clone()) {
                return None;
            }
        }
        let _loading_guard = LoadingModuleGuard {
            set: self.loading_modules.clone(),
            path: canonical.clone(),
        };

        let source = std::fs::read_to_string(&file_path).ok()?;
        let source_id = self.next_source_id.fetch_add(1, Ordering::SeqCst) + 1;
        lock_write(&self.loaded_sources_by_id).push((source_id, canonical.clone(), source.clone()));
        let mut lexer = izel_lexer::Lexer::new(&source, izel_span::SourceId(source_id));
        let mut tokens = Vec::new();
        loop {
            let token = lexer.next_token();
            if token.kind == TokenKind::Eof {
                break;
            }
            tokens.push(token);
        }

        let mut parser = izel_parser::Parser::new(tokens, source.clone());
        let cst = parser.parse_source_file();

        let new_mod_scope = Arc::new(Scope::new(None));
        let prev_scope = self.current_scope.clone();
        let prev_base = self.base_path.clone();

        self.current_scope = new_mod_scope.clone();
        self.base_path = file_path.parent().map(|parent| parent.to_path_buf());

        self.resolve_source_file(&cst, &source);

        self.current_scope = prev_scope;
        self.base_path = prev_base;

        lock_write(&self.loaded_csts_by_path)
            .insert(canonical.clone(), (cst.clone(), source.clone()));
        self.record_module_path(name, &canonical);
        lock_write(&self.loaded_csts).insert(name.to_string(), (cst, source));
        lock_write(&self.loaded_modules).insert(canonical.clone(), new_mod_scope.clone());

        Some((new_mod_scope, Some(canonical)))
    }

    fn record_module_path(&self, name: &str, canonical: &PathBuf) {
        let mut paths = lock_write(&self.loaded_module_paths);
        let entry = paths.entry(name.to_string()).or_default();
        if !entry.contains(canonical) {
            entry.push(canonical.clone());
        }
    }

    pub fn next_id(&self) -> DefId {
        DefId(self.next_def_id.fetch_add(1, Ordering::SeqCst) as usize)
    }

    pub fn resolve_source_file(&mut self, node: &SyntaxNode, source: &str) {
        self.resolve_children(node, source);
    }

    fn span_text<'a>(&self, source: &'a str, span: Span) -> Option<&'a str> {
        source.get(span.lo.0 as usize..span.hi.0 as usize)
    }

    fn resolve_node(&mut self, child_node: &SyntaxNode, source: &str) {
        match child_node.kind {
            NodeKind::ForgeDecl => self.resolve_forge_decl(child_node, source),
            NodeKind::ShapeDecl => self.resolve_named_decl(child_node, TokenKind::Shape, source),
            NodeKind::ScrollDecl => self.resolve_named_decl(child_node, TokenKind::Scroll, source),
            NodeKind::WardDecl => self.resolve_ward_decl(child_node, source),
            NodeKind::DualDecl => self.resolve_named_decl(child_node, TokenKind::Dual, source),
            NodeKind::ImplBlock => self.resolve_impl_block(child_node, source),
            NodeKind::TypeAlias => self.resolve_named_decl(child_node, TokenKind::Type, source),
            NodeKind::Param | NodeKind::ParamPart => self.resolve_param(child_node, source),
            NodeKind::Block => self.resolve_block(child_node, source),
            NodeKind::ZoneExpr => self.resolve_zone_expr(child_node, source),
            NodeKind::BindExpr => self.resolve_bind_expr(child_node, source),
            NodeKind::BranchExpr => self.resolve_branch_expr(child_node, source),
            NodeKind::EachExpr => self.resolve_each_expr(child_node, source),
            NodeKind::LetStmt => self.resolve_let_stmt(child_node, source),
            NodeKind::DrawDecl => self.resolve_draw_decl(child_node, source),
            _ => self.resolve_children(child_node, source),
        }
    }

    fn resolve_children(&mut self, node: &SyntaxNode, source: &str) {
        for child in &node.children {
            match child {
                SyntaxElement::Node(child_node) => self.resolve_node(child_node, source),
                SyntaxElement::Token(t) => {
                    if Self::is_naming_ident(t.kind) {
                        let span = t.span;
                        if let Some(name) = self.span_text(source, span) {
                            if let Some(sym) = self.current_scope.resolve(name) {
                                lock_write(&self.def_ids).insert(span, sym.def_id);
                            }
                        }
                    }
                }
            }
        }
    }

    fn resolve_impl_block(&mut self, node: &SyntaxNode, source: &str) {
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if Self::is_naming_ident(t.kind) => {
                    if let Some(name) = self.span_text(source, t.span) {
                        if let Some(sym) = self.current_scope.resolve(name) {
                            lock_write(&self.def_ids).insert(t.span, sym.def_id);
                        }
                    }
                }
                SyntaxElement::Node(n) => self.resolve_node(n, source),
                SyntaxElement::Token(_) => {}
            }
        }
    }

    fn resolve_block(&mut self, node: &SyntaxNode, source: &str) {
        let parent = self.current_scope.clone();
        self.current_scope = Arc::new(Scope::new(Some(parent.clone())));

        self.resolve_children(node, source);

        self.current_scope = parent;
    }

    fn resolve_zone_expr(&mut self, node: &SyntaxNode, source: &str) {
        let parent = self.current_scope.clone();
        self.current_scope = Arc::new(Scope::new(Some(parent.clone())));

        let mut defined_zone = false;
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if !defined_zone && Self::is_naming_ident(t.kind) => {
                    if let Some(name) = self.span_text(source, t.span) {
                        let id = self.next_id();
                        self.current_scope.define(name.to_string(), t.span, id);
                        lock_write(&self.def_ids).insert(t.span, id);
                        defined_zone = true;
                    }
                }
                SyntaxElement::Node(n) => self.resolve_node(n, source),
                SyntaxElement::Token(_) => {}
            }
        }

        self.current_scope = parent;
    }

    fn resolve_bind_expr(&mut self, node: &SyntaxNode, source: &str) {
        let parent = self.current_scope.clone();
        self.current_scope = Arc::new(Scope::new(Some(parent.clone())));

        let mut in_params = false;
        let mut in_type = false;
        let mut type_depth: usize = 0;
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::Bar => {
                    in_params = !in_params;
                    in_type = false;
                    type_depth = 0;
                }
                SyntaxElement::Token(t) if in_params && t.kind == TokenKind::Colon => {
                    in_type = true;
                }
                SyntaxElement::Token(t)
                    if in_params
                        && in_type
                        && matches!(
                            t.kind,
                            TokenKind::Lt | TokenKind::OpenParen | TokenKind::OpenBracket
                        ) =>
                {
                    type_depth += 1;
                }
                SyntaxElement::Token(t)
                    if in_params
                        && in_type
                        && matches!(
                            t.kind,
                            TokenKind::Gt | TokenKind::CloseParen | TokenKind::CloseBracket
                        ) =>
                {
                    type_depth = type_depth.saturating_sub(1);
                }
                SyntaxElement::Token(t)
                    if in_params && t.kind == TokenKind::Comma && type_depth == 0 =>
                {
                    in_type = false;
                }
                SyntaxElement::Token(t) if in_params && Self::is_naming_ident(t.kind) => {
                    if let Some(name) = self.span_text(source, t.span) {
                        if in_type {
                            if let Some(sym) = self.current_scope.resolve(name) {
                                lock_write(&self.def_ids).insert(t.span, sym.def_id);
                            }
                        } else {
                            let id = self.next_id();
                            self.current_scope.define(name.to_string(), t.span, id);
                            lock_write(&self.def_ids).insert(t.span, id);
                        }
                    }
                }
                SyntaxElement::Node(n) => self.resolve_node(n, source),
                SyntaxElement::Token(_) => {}
            }
        }

        self.current_scope = parent;
    }

    fn is_naming_ident(kind: TokenKind) -> bool {
        kind.is_naming_ident()
    }

    fn define_pattern_bindings(&mut self, node: &SyntaxNode, source: &str, saw_tilde: bool) {
        let mut local_saw_tilde = saw_tilde;
        for (idx, child) in node.children.iter().enumerate() {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::Tilde => {
                    local_saw_tilde = true;
                }
                SyntaxElement::Token(t)
                    if matches!(
                        t.kind,
                        TokenKind::Comma
                            | TokenKind::OpenParen
                            | TokenKind::CloseParen
                            | TokenKind::OpenBrace
                            | TokenKind::CloseBrace
                            | TokenKind::Colon
                            | TokenKind::DoubleColon
                    ) =>
                {
                    local_saw_tilde = false;
                }
                SyntaxElement::Token(t) if Self::is_naming_ident(t.kind) => {
                    let prev_non_trivia = node.children[..idx].iter().rev().find(|c| {
                        !matches!(
                            c,
                            SyntaxElement::Token(tok)
                                if matches!(tok.kind, TokenKind::Whitespace | TokenKind::Comment)
                        )
                    });
                    if matches!(
                        prev_non_trivia,
                        Some(SyntaxElement::Token(tok)) if tok.kind == TokenKind::DoubleColon
                    ) {
                        local_saw_tilde = false;
                        continue;
                    }
                    let next_non_trivia = node.children[idx + 1..].iter().find(|c| {
                        !matches!(
                            c,
                            SyntaxElement::Token(tok)
                                if matches!(tok.kind, TokenKind::Whitespace | TokenKind::Comment)
                        )
                    });
                    if matches!(
                        next_non_trivia,
                        Some(SyntaxElement::Token(tok))
                            if matches!(
                                tok.kind,
                                TokenKind::Colon
                                    | TokenKind::OpenBrace
                                    | TokenKind::OpenParen
                                    | TokenKind::DoubleColon
                            )
                    ) {
                        local_saw_tilde = false;
                        continue;
                    }
                    let was_tilde = local_saw_tilde;
                    local_saw_tilde = false;
                    if let Some(name) = self.span_text(source, t.span) {
                        if name == "_" {
                            continue;
                        }
                        if was_tilde {
                            if let Some(existing) = self.current_scope.resolve(name) {
                                lock_write(&self.def_ids).insert(t.span, existing.def_id);
                                continue;
                            }
                        }
                        let id = self.next_id();
                        self.current_scope.define(name.to_string(), t.span, id);
                        lock_write(&self.def_ids).insert(t.span, id);
                    }
                }
                SyntaxElement::Node(sub) => {
                    self.define_pattern_bindings(sub, source, local_saw_tilde);
                    local_saw_tilde = false;
                }
                _ => {}
            }
        }
    }

    fn resolve_branch_expr(&mut self, node: &SyntaxNode, source: &str) {
        let outer = self.current_scope.clone();
        let mut in_arms = false;
        let mut arm_scope_active = false;
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::OpenBrace => {
                    in_arms = true;
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::CloseBrace => {
                    if arm_scope_active {
                        self.current_scope = outer.clone();
                        arm_scope_active = false;
                    }
                    in_arms = false;
                }
                SyntaxElement::Node(n) if in_arms && n.kind == NodeKind::Pattern => {
                    self.current_scope = Arc::new(Scope::new(Some(outer.clone())));
                    arm_scope_active = true;
                    self.define_pattern_bindings(n, source, false);
                }
                SyntaxElement::Node(n) => {
                    self.resolve_node(n, source);
                }
                _ => {}
            }
        }
        self.current_scope = outer;
    }

    fn resolve_each_expr(&mut self, node: &SyntaxNode, source: &str) {
        let outer = self.current_scope.clone();
        let mut saw_in = false;
        let mut var_nodes: Vec<&SyntaxNode> = Vec::new();
        let mut after_in_nodes: Vec<&SyntaxNode> = Vec::new();
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::In => {
                    saw_in = true;
                }
                SyntaxElement::Node(n) if !saw_in => var_nodes.push(n),
                SyntaxElement::Node(n) => after_in_nodes.push(n),
                _ => {}
            }
        }
        if let Some((iter_node, body_nodes)) = after_in_nodes.split_first() {
            self.resolve_node(iter_node, source);
            self.current_scope = Arc::new(Scope::new(Some(outer.clone())));
            for v in var_nodes {
                self.define_pattern_bindings(v, source, false);
            }
            for b in body_nodes {
                self.resolve_node(b, source);
            }
            self.current_scope = outer;
        } else {
            self.resolve_children(node, source);
        }
    }

    fn resolve_let_stmt(&mut self, node: &SyntaxNode, source: &str) {
        let mut found_let_or_tilde = false;
        let mut saw_tilde = false;
        let mut found_binding = false;
        let mut binding_token: Option<Span> = None;
        let mut binding_node: Option<&SyntaxNode> = None;
        let mut rhs_nodes: Vec<&SyntaxNode> = Vec::new();

        for child in &node.children {
            match child {
                SyntaxElement::Token(t)
                    if !found_binding
                        && (t.kind == TokenKind::Let || t.kind == TokenKind::Tilde) =>
                {
                    found_let_or_tilde = true;
                    if t.kind == TokenKind::Tilde {
                        saw_tilde = true;
                    }
                }
                SyntaxElement::Token(t)
                    if found_let_or_tilde && !found_binding && Self::is_naming_ident(t.kind) =>
                {
                    binding_token = Some(t.span);
                    found_binding = true;
                }
                SyntaxElement::Node(n)
                    if found_let_or_tilde
                        && !found_binding
                        && (n.kind == NodeKind::Ident
                            || n.kind == NodeKind::Identifier
                            || n.kind == NodeKind::Pattern) =>
                {
                    binding_node = Some(n);
                    found_binding = true;
                }
                SyntaxElement::Node(n) => {
                    rhs_nodes.push(n);
                }
                _ => {}
            }
        }

        for rhs in rhs_nodes {
            self.resolve_node(rhs, source);
        }

        if let Some(span) = binding_token {
            if let Some(name) = self.span_text(source, span) {
                let existing = if saw_tilde {
                    self.current_scope.resolve(name)
                } else {
                    None
                };
                if let Some(existing) = existing {
                    lock_write(&self.def_ids).insert(span, existing.def_id);
                } else {
                    let id = self.next_id();
                    self.current_scope.define(name.to_string(), span, id);
                    lock_write(&self.def_ids).insert(span, id);
                }
            }
        } else if let Some(pat_node) = binding_node {
            self.define_pattern_bindings(pat_node, source, saw_tilde);
        }
    }

    fn resolve_named_decl(&mut self, node: &SyntaxNode, keyword: TokenKind, source: &str) {
        let mut found_kw = false;
        let mut defined = false;
        for child in &node.children {
            match child {
                SyntaxElement::Token(token) => {
                    if !defined && !found_kw && token.kind == keyword {
                        found_kw = true;
                    } else if !defined && found_kw && Self::is_naming_ident(token.kind) {
                        let span = token.span;
                        if let Some(name) = self.span_text(source, span) {
                            let id = self.next_id();
                            self.current_scope.define(name.to_string(), span, id);
                            let mut map = lock_write(&self.def_ids);
                            map.insert(span, id);
                            map.insert(node.span(), id);
                            defined = true;
                        }
                    }
                }
                SyntaxElement::Node(n) => {
                    self.resolve_node(n, source);
                }
            }
        }
    }

    fn resolve_named_decl_only(&mut self, node: &SyntaxNode, keyword: TokenKind, source: &str) {
        let mut found_kw = false;
        for child in &node.children {
            if let SyntaxElement::Token(token) = child {
                if !found_kw && token.kind == keyword {
                    found_kw = true;
                } else if found_kw && Self::is_naming_ident(token.kind) {
                    let span = token.span;
                    if let Some(name) = self.span_text(source, span) {
                        let id = self.next_id();

                        self.current_scope.define(name.to_string(), span, id);
                        let mut map = lock_write(&self.def_ids);
                        map.insert(span, id);
                        map.insert(node.span(), id);
                        return;
                    }
                }
            }
        }
    }

    fn resolve_forge_decl(&mut self, node: &SyntaxNode, source: &str) {
        self.resolve_named_decl_only(node, TokenKind::Forge, source);

        let parent = self.current_scope.clone();
        self.current_scope = Arc::new(Scope::new(Some(parent.clone())));

        self.resolve_children(node, source);

        self.current_scope = parent;
    }

    fn resolve_param(&mut self, node: &SyntaxNode, source: &str) {
        let mut defined_name = false;
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if Self::is_naming_ident(t.kind) && !defined_name => {
                    if let Some(name) = self.span_text(source, t.span) {
                        let id = self.next_id();
                        self.current_scope.define(name.to_string(), t.span, id);
                        lock_write(&self.def_ids).insert(t.span, id);
                        defined_name = true;
                    }
                }
                SyntaxElement::Node(n) => self.resolve_node(n, source),
                _ => {}
            }
        }
    }

    fn resolve_ward_decl(&mut self, node: &SyntaxNode, source: &str) {
        let mut name_info = None;
        let mut found_ward = false;
        for child in &node.children {
            if let SyntaxElement::Token(token) = child {
                if !found_ward && token.kind == TokenKind::Ward {
                    found_ward = true;
                } else if found_ward && Self::is_naming_ident(token.kind) {
                    let span = token.span;
                    if let Some(name) = self.span_text(source, span) {
                        name_info = Some((name.to_string(), span));
                        break;
                    }
                }
            }
        }

        if let Some((name, span)) = name_info {
            let id = self.next_id();
            let new_scope = Arc::new(Scope::new(Some(self.current_scope.clone())));
            self.current_scope
                .define_module(name, span, id, new_scope.clone());
            lock_write(&self.def_ids).insert(span, id);

            // Push scope
            let parent = self.current_scope.clone();
            self.current_scope = new_scope;

            // Resolve elements inside the ward
            self.resolve_children(node, source);

            // Pop scope
            self.current_scope = parent;
        }
    }

    fn resolve_draw_decl(&mut self, node: &SyntaxNode, source: &str) {
        let mut path = vec![];
        let mut is_wildcard = false;
        let mut saw_draw = !node
            .children
            .iter()
            .any(|c| matches!(c, SyntaxElement::Token(t) if t.kind == TokenKind::Draw));

        for child in &node.children {
            if let SyntaxElement::Token(t) = child {
                match t.kind {
                    TokenKind::Draw if !saw_draw => {
                        saw_draw = true;
                    }
                    k if saw_draw && Self::is_naming_ident(k) => {
                        if let Some(name) = self.span_text(source, t.span) {
                            path.push((name.to_string(), t.span));
                        }
                    }
                    TokenKind::Star => {
                        is_wildcard = true;
                    }
                    _ => {}
                }
            }
        }

        let _ = is_wildcard; // Silencing warning while behavior is wildcard-by-default

        if path.is_empty() {
            return;
        }

        let mut current_scope = self.current_scope.clone();
        let mut pending_modules: Vec<(Arc<Scope>, String, Span, Arc<Scope>)> = Vec::new();

        // Traverse/Build path; stage intermediate stub scopes until the target resolves
        let mut full_path = String::new();
        for (i, (name, span)) in path.iter().enumerate() {
            if !full_path.is_empty() {
                full_path.push('/');
            }
            full_path.push_str(name);
            let is_last = i == path.len() - 1;

            let symbol = current_scope.resolve_local(name);
            match symbol {
                Some(sym) if sym.is_module => {
                    let Some(module_scope) = sym.module_scope.clone() else {
                        return;
                    };
                    if is_last {
                        if let Some((path, _)) = lock_read(&self.loaded_modules)
                            .iter()
                            .find(|(_, s)| Arc::ptr_eq(s, &module_scope))
                        {
                            lock_write(&self.draw_target_paths).insert(node.span(), path.clone());
                        }
                    }
                    current_scope = module_scope;
                }
                None => {
                    let new_mod_scope = match self.load_module_with_path(&full_path) {
                        Some((scope, canonical)) => {
                            if is_last {
                                if let Some(path) = canonical {
                                    lock_write(&self.draw_target_paths).insert(node.span(), path);
                                }
                            }
                            scope
                        }
                        None if is_last => return,
                        None => Arc::new(Scope::new(None)),
                    };
                    pending_modules.push((
                        current_scope.clone(),
                        name.clone(),
                        *span,
                        new_mod_scope.clone(),
                    ));
                    current_scope = new_mod_scope;
                }
                Some(sym) => {
                    // Symbol exists in `current_scope` but is not a module.
                    // On the final segment of a non-wildcard `draw`, import only that symbol
                    // rather than merging the entire parent module into `self.current_scope`.
                    if is_last && !is_wildcard {
                        for (parent, mod_name, mod_span, mod_scope) in pending_modules.drain(..) {
                            let id = self.next_id();
                            parent.define_module(mod_name, mod_span, id, mod_scope);
                        }
                        self.current_scope
                            .define(name.clone(), sym.span, sym.def_id);
                    }
                    return;
                }
            }

            if is_last {
                for (parent, mod_name, mod_span, mod_scope) in pending_modules.drain(..) {
                    let id = self.next_id();
                    parent.define_module(mod_name, mod_span, id, mod_scope);
                }
                self.current_scope.merge_scope(&current_scope);
            }
        }
    }
}

/// Resolves a dependency module from `IZEL_DEP_PATHS` (`name=dir;name2=dir2`).
/// Supports `draw dep` (resolving `<dir>/src/lib.iz`) and `draw dep/sub`
/// (resolving `<dir>/src/sub.iz` or `<dir>/sub.iz`).
pub fn resolve_dep_module_path(
    name: &str,
    dep_paths_env: Option<&str>,
) -> Option<std::path::PathBuf> {
    if name.contains("..") || name.contains('\\') || name.starts_with('/') {
        return None;
    }
    let raw = dep_paths_env?;
    let (pkg, sub) = match name.split_once('/') {
        Some((p, s)) => (p, Some(s)),
        None => (name, None),
    };
    for entry in raw.split(';') {
        if let Some((dep_name, dep_dir)) = entry.split_once('=') {
            if dep_name.trim() == pkg {
                let root = std::path::PathBuf::from(dep_dir.trim());
                let candidates = match sub {
                    Some(rest) => vec![
                        root.join("src").join(format!("{}.iz", rest)),
                        root.join(format!("{}.iz", rest)),
                    ],
                    None => vec![root.join("src/lib.iz"), root.join("lib.iz")],
                };
                if let Some(found) = candidates.into_iter().find(|p| p.exists()) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Resolves a `std/<module>` source path with an explicit executable path for
/// `<exe_dir>/../std` and `<exe_dir>/std` discovery (installed toolchain layout).
pub fn resolve_std_module_path_with_exe(
    base: &std::path::Path,
    stripped: &str,
    env_std_dir: Option<&str>,
    exe_path: Option<&std::path::Path>,
) -> std::path::PathBuf {
    let rel = format!("{}.iz", stripped);
    if let Some(std_dir) = env_std_dir {
        let candidate = std::path::PathBuf::from(std_dir).join(&rel);
        if candidate.exists() {
            return candidate;
        }
    }
    for ancestor in base.ancestors() {
        let candidate = ancestor.join("std").join(&rel);
        if candidate.exists() {
            return candidate;
        }
    }
    if let Some(exe_dir) = exe_path.and_then(|p| p.parent()) {
        for candidate in [
            exe_dir.join("../std").join(&rel),
            exe_dir.join("std").join(&rel),
        ] {
            if candidate.exists() {
                return candidate;
            }
        }
    }
    std::path::PathBuf::from("std").join(rel)
}

/// Resolves a `std/<module>` source path by checking `IZEL_STD_PATH` (if provided),
/// ancestor directories of `base`, and `<exe_dir>/../std` / `<exe_dir>/std`.
pub fn resolve_std_module_path(
    base: &std::path::Path,
    stripped: &str,
    env_std_dir: Option<&str>,
) -> std::path::PathBuf {
    let exe = std::env::current_exe().ok();
    resolve_std_module_path_with_exe(base, stripped, env_std_dir, exe.as_deref())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0292_resolve_tests {
    use super::*;
    use izel_lexer::Lexer;
    use izel_parser::{cst::SyntaxNode, Parser};
    use izel_span::SourceId;

    fn parse_cst(src: &str) -> SyntaxNode {
        let mut lexer = Lexer::new(src, SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = Parser::new(tokens, src.to_string());
        parser.parse_source_file()
    }

    #[test]
    fn test_v0292_resolve_each_expr_and_cycle_guard() {
        // 1. Resolve `each x in xs { let y = x; }`
        let src = "forge main() { let xs = [1, 2]; each x in xs { let y = x; } }";
        let cst = parse_cst(src);
        let mut resolver = Resolver::new(None);
        resolver.resolve_source_file(&cst, src);

        // 2. Cycle guard and unreadable file in load_module
        let dir = std::env::temp_dir().join(format!("izel_res_cyc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a_path = dir.join("a.iz");
        let b_path = dir.join("b.iz");
        std::fs::write(&a_path, "draw b\nforge fa() -> i32 { give 1 }\n").unwrap();
        std::fs::write(&b_path, "draw a\nforge fb() -> i32 { give 2 }\n").unwrap();

        let src_a = std::fs::read_to_string(&a_path).unwrap();
        let cst_a = parse_cst(&src_a);
        let mut res2 = Resolver::new(Some(dir.clone()));
        res2.resolve_source_file(&cst_a, &src_a);

        // Unreadable path (directory as file) hits read_to_string Err branch
        let subdir = dir.join("not_a_file.iz");
        std::fs::create_dir_all(&subdir).unwrap();
        assert!(res2.load_module("not_a_file").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0292_resolve_branch_zone_wildcard_and_non_module_draw() {
        let src = r#"
            forge demo(x: i64) -> i64 {
                let existing = 1;
                draw existing;
                let z = zone scratch {
                    let v = scratch;
                    v
                };
                branch x {
                    a => a,
                    _ => 0,
                }
            }
        "#;
        let cst = parse_cst(src);
        let mut resolver = Resolver::new(None);
        resolver.resolve_node(&cst, src);

        // Also cover EachExpr without `in` token -> else branch resolve_children (L423)
        let synthetic_each = SyntaxNode {
            kind: NodeKind::EachExpr,
            children: vec![],
        };
        resolver.resolve_node(&synthetic_each, src);

        // Cover impl resolving known type (L270), empty branch (L378), let pattern node (L455-457, L488),
        // param with extra ident token (L556), and ward with non-ident token (L577).
        let extra_src = r#"
            form Boxed { v: i64 }
            impl Boxed {
                forge get(self: &Boxed) -> i64 { give 0; }
            }
            forge f(x: i64) -> i64 {
                let (a, b) = (1, 2);
                branch x {}
                give a + b;
            }
        "#;
        let cst2 = parse_cst(extra_src);
        let mut res2 = Resolver::new(None);
        res2.resolve_node(&cst2, extra_src);

        // Synthetic nodes to hit remaining resolver guard branches cleanly
        let tok = |kind, start, end| {
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: izel_span::Span::new(
                    izel_span::BytePos(start),
                    izel_span::BytePos(end),
                    izel_span::SourceId(0),
                ),
            })
        };
        let let_ident_node = SyntaxNode {
            kind: NodeKind::LetStmt,
            children: vec![
                tok(TokenKind::Let, 0, 3),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Ident,
                    children: vec![tok(TokenKind::Ident, 4, 5)],
                }),
            ],
        };
        res2.resolve_node(&let_ident_node, "let a");
        let let_identifier_node = SyntaxNode {
            kind: NodeKind::LetStmt,
            children: vec![
                tok(TokenKind::Let, 0, 3),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Identifier,
                    children: vec![tok(TokenKind::Ident, 4, 5)],
                }),
            ],
        };
        res2.resolve_node(&let_identifier_node, "let a");
        let let_no_binding = SyntaxNode {
            kind: NodeKind::LetStmt,
            children: vec![tok(TokenKind::Let, 0, 3), tok(TokenKind::Semicolon, 3, 4)],
        };
        res2.resolve_node(&let_no_binding, "let;");
        let param_two_idents = SyntaxNode {
            kind: NodeKind::Param,
            children: vec![tok(TokenKind::Ident, 0, 1), tok(TokenKind::Ident, 2, 3)],
        };
        res2.resolve_node(&param_two_idents, "a b");
        let ward_non_ident = SyntaxNode {
            kind: NodeKind::WardDecl,
            children: vec![tok(TokenKind::Ward, 0, 4), tok(TokenKind::Semicolon, 4, 5)],
        };
        res2.resolve_node(&ward_non_ident, "ward;");

        // Wave 5C: cover circular load (L167-168), unreadable/invalid-UTF8 file (L174-176),
        // existing symbol resolution (L270-271), EachExpr multi-body & empty (L413, L420, L424)
        let tmp = std::env::temp_dir().join(format!("izel_res_w5c_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let a_path = tmp.join("cyc_a.iz");
        let b_path = tmp.join("cyc_b.iz");
        let bad_path = tmp.join("bad_utf8.iz");
        std::fs::write(&a_path, "draw cyc_b;\nforge fa() -> i64 { 1 }\n").unwrap();
        std::fs::write(&b_path, "draw cyc_a;\nforge fb() -> i64 { 2 }\n").unwrap();
        std::fs::write(&bad_path, [0xFFu8, 0xFE, 0xFD]).unwrap();
        let mut r_fs = Resolver::new(Some(tmp.clone()));
        let _ = r_fs.load_module("cyc_a");
        let _ = r_fs.load_module("bad_utf8");
        let _ = std::fs::remove_dir_all(&tmp);

        // Existing symbol resolution inside Ident node (L270-271) + EachExpr multi-body & empty (L413, L420, L424)
        let mut r_sym = Resolver::new(None);
        r_sym.current_scope.define(
            "x".into(),
            Span::new(izel_span::BytePos(0), izel_span::BytePos(1), SourceId(0)),
            DefId(1),
        );
        let id_node = SyntaxNode {
            kind: NodeKind::Ident,
            children: vec![tok(TokenKind::Ident, 0, 1)],
        };
        r_sym.resolve_node(&id_node, "x");

        let each_multi = SyntaxNode {
            kind: NodeKind::EachExpr,
            children: vec![
                tok(TokenKind::Each, 0, 4),
                tok(TokenKind::Ident, 5, 6),
                tok(TokenKind::In, 7, 9),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Ident,
                    children: vec![tok(TokenKind::Ident, 10, 11)],
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Block,
                    children: vec![],
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Block,
                    children: vec![],
                }),
            ],
        };
        r_sym.resolve_node(&each_multi, "each i in x {} {}");
        let each_empty = SyntaxNode {
            kind: NodeKind::EachExpr,
            children: vec![tok(TokenKind::Each, 0, 4), tok(TokenKind::In, 5, 7)],
        };
        r_sym.resolve_node(&each_empty, "each in");
    }

    #[test]
    fn wave7_resolve_remaining_branches() {
        use izel_lexer::{Token, TokenKind};
        use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
        use izel_span::{BytePos, SourceId, Span};

        // L270: ImplBlock referencing an already-defined type in scope
        let src = "shape Foo { x: i64 } impl Foo { forge bar() -> i64 { give 1 } }";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(toks, src.to_string());
        let root = parser.parse_source_file();
        let mut resolver = Resolver::new(None);
        resolver.resolve_source_file(&root, src);

        // Synthetic LetStmt with extra Ident after binding (L447 F) and non-Pattern Node before binding (L457 F)
        let let_src = "let x y = 1";
        let mk_tok = |kind: TokenKind, s: usize, e: usize| {
            SyntaxElement::Token(Token::new(
                kind,
                Span::new(BytePos(s as u32), BytePos(e as u32), SourceId(0)),
            ))
        };
        let syn_let = SyntaxNode {
            kind: NodeKind::LetStmt,
            children: vec![
                mk_tok(TokenKind::Let, 0, 3),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Literal,
                    children: vec![mk_tok(TokenKind::Semicolon, 10, 11)],
                }),
                mk_tok(TokenKind::Ident, 4, 5),
                mk_tok(TokenKind::Ident, 6, 7),
            ],
        };
        resolver.resolve_let_stmt(&syn_let, let_src);

        // Synthetic WardDecl with non-Ident token after Ward (L577 F)
        let ward_src = "ward ; W";
        let syn_ward = SyntaxNode {
            kind: NodeKind::WardDecl,
            children: vec![
                mk_tok(TokenKind::Ward, 0, 4),
                mk_tok(TokenKind::Semicolon, 5, 6),
                mk_tok(TokenKind::Ident, 7, 8),
            ],
        };
        resolver.resolve_ward_decl(&syn_ward, ward_src);
    }

    #[test]
    fn wave8_unit_resolve_closure() {
        use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
        use izel_span::{BytePos, SourceId, Span};

        let tmp = std::env::temp_dir().join(format!("izel_resolve_w8_u_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("a.iz"), "draw b\nforge fa() -> i64 { give 1 }\n").unwrap();
        std::fs::write(tmp.join("b.iz"), "draw a\nforge fb() -> i64 { give 2 }\n").unwrap();
        std::fs::write(tmp.join("bad.iz"), [0xffu8, 0xfe, 0xfd]).unwrap();

        let src = "draw a\ndraw bad\nshape Foo { x: i64 }\nward 123 {}\n";
        let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let root = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let mut r = Resolver::new(Some(tmp.clone()));
        r.resolve_source_file(&root, src);

        let syn_src = "Foo a b";
        let tok = |kind, lo, hi| {
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: Span {
                    lo: BytePos(lo),
                    hi: BytePos(hi),
                    source_id: SourceId(0),
                },
            })
        };
        let syn_root = SyntaxNode::new(
            NodeKind::SourceFile,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::ImplBlock,
                    vec![tok(TokenKind::Ident, 0, 3)],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::LetStmt,
                    vec![
                        tok(TokenKind::Let, 0, 0),
                        SyntaxElement::Node(SyntaxNode::new(
                            NodeKind::Ident,
                            vec![tok(TokenKind::Ident, 4, 5)],
                        )),
                    ],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::LetStmt,
                    vec![
                        tok(TokenKind::Let, 0, 0),
                        SyntaxElement::Node(SyntaxNode::new(
                            NodeKind::Identifier,
                            vec![tok(TokenKind::Ident, 4, 5)],
                        )),
                    ],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::LetStmt,
                    vec![
                        tok(TokenKind::Let, 0, 0),
                        SyntaxElement::Node(SyntaxNode::new(
                            NodeKind::Pattern,
                            vec![tok(TokenKind::Ident, 6, 7)],
                        )),
                    ],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::LetStmt,
                    vec![tok(TokenKind::Ident, 4, 5), tok(TokenKind::Let, 0, 0)],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::WardDecl,
                    vec![
                        tok(TokenKind::Ident, 4, 5),
                        tok(TokenKind::Ward, 0, 0),
                        tok(TokenKind::Ident, 6, 7),
                    ],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Param,
                    vec![tok(TokenKind::Ident, 4, 5), tok(TokenKind::Ident, 6, 7)],
                )),
            ],
        );
        r.resolve_source_file(&syn_root, syn_src);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn remove_loading_module_recovers_from_poisoned_lock() {
        let set = Arc::new(RwLock::new(HashSet::new()));
        let p = PathBuf::from("poisoned.iz");
        set.write().unwrap().insert(p.clone());
        let set_clone = set.clone();
        let _ = std::thread::spawn(move || {
            let _guard = set_clone.write().unwrap();
            panic!("intentional poison");
        })
        .join();
        assert!(set.is_poisoned());
        remove_loading_module(&set, &p);
        assert!(!lock_read(&set).contains(&p));
    }

    #[test]
    fn struct_pattern_binds_only_field_patterns_and_shorthands() {
        let src = "shape Point { x: i32, y: i32 }\nforge f(p: Point) -> i32 { branch p { Point { x: a, y, _ } => a + y, _ => 0 } }";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let done = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if done {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let mut r = Resolver::new(None);
        r.resolve_source_file(&cst, src);

        // Also cover whitespace/comment trivia before `:` inside struct patterns
        let tok = |kind, start, end| {
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: izel_span::Span::new(
                    izel_span::BytePos(start),
                    izel_span::BytePos(end),
                    izel_span::SourceId(0),
                ),
            })
        };
        let syn_src = "Point { x : a, y, _ }";
        let pat_node = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                tok(TokenKind::Ident, 0, 5),
                tok(TokenKind::OpenBrace, 6, 7),
                tok(TokenKind::Ident, 8, 9),
                tok(TokenKind::Whitespace, 9, 10),
                tok(TokenKind::Colon, 10, 11),
                tok(TokenKind::Ident, 12, 13),
                tok(TokenKind::Comma, 13, 14),
                tok(TokenKind::Ident, 15, 16),
                tok(TokenKind::Comma, 16, 17),
                tok(TokenKind::Ident, 18, 19),
                tok(TokenKind::CloseBrace, 20, 21),
            ],
        };
        r.define_pattern_bindings(&pat_node, syn_src, false);
        assert!(r.current_scope.resolve("a").is_some());
        assert!(r.current_scope.resolve("y").is_some());
        assert!(r.current_scope.resolve("x").is_none());
        assert!(r.current_scope.resolve("Point").is_some()); // from shape Point above, not re-bound as local

        // Nested brace depth: Outer { inner: Inner { p }, q } must still bind q after inner CloseBrace
        let nested_src = "Outer { inner: Inner { p }, q }";
        let nested_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                tok(TokenKind::Ident, 0, 5), // Outer
                tok(TokenKind::OpenBrace, 6, 7),
                tok(TokenKind::Ident, 8, 13), // inner
                tok(TokenKind::Colon, 13, 14),
                tok(TokenKind::Ident, 15, 20), // Inner
                tok(TokenKind::OpenBrace, 21, 22),
                tok(TokenKind::Ident, 23, 24), // p
                tok(TokenKind::CloseBrace, 25, 26),
                tok(TokenKind::Comma, 26, 27),
                tok(TokenKind::Ident, 28, 29), // q
                tok(TokenKind::CloseBrace, 30, 31),
            ],
        };
        r.define_pattern_bindings(&nested_pat, nested_src, false);
        assert!(r.current_scope.resolve("p").is_some());
        assert!(r.current_scope.resolve("q").is_some());

        // Unit qualified path pattern (Mod::None) must NOT bind Mod or None as locals
        let unit_src = "Mod::None";
        let unit_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                tok(TokenKind::Ident, 0, 3),
                tok(TokenKind::DoubleColon, 3, 5),
                tok(TokenKind::Ident, 5, 9),
            ],
        };
        r.define_pattern_bindings(&unit_pat, unit_src, false);
        assert!(r.current_scope.resolve("Mod").is_none());
        assert!(r.current_scope.resolve("None").is_none());

        // Nested tilde pattern: Some(~p) reuses existing p binding
        let existing_p_id = r.current_scope.resolve("p").unwrap().def_id;
        let tilde_src = "Some(~p)";
        let tilde_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                tok(TokenKind::Ident, 0, 4),
                tok(TokenKind::OpenParen, 4, 5),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Pattern,
                    children: vec![tok(TokenKind::Tilde, 5, 6), tok(TokenKind::Ident, 6, 7)],
                }),
                tok(TokenKind::CloseParen, 7, 8),
            ],
        };
        r.define_pattern_bindings(&tilde_pat, tilde_src, false);
        assert_eq!(r.current_scope.resolve("p").unwrap().def_id, existing_p_id);

        // Sibling after ~existing must get a fresh def_id, not reuse outer def_id
        let sp = |lo: u32, hi: u32| {
            Span::new(
                izel_span::BytePos(lo),
                izel_span::BytePos(hi),
                izel_span::SourceId(0),
            )
        };
        let outer_q_id = r.next_id();
        r.current_scope
            .define("q".to_string(), sp(0, 1), outer_q_id);
        let sib_src = "{~p, q}";
        let sib_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                tok(TokenKind::OpenBrace, 0, 1),
                tok(TokenKind::Tilde, 1, 2),
                tok(TokenKind::Ident, 2, 3),
                tok(TokenKind::Comma, 3, 4),
                tok(TokenKind::Ident, 5, 6),
                tok(TokenKind::CloseBrace, 6, 7),
            ],
        };
        let child_scope = Arc::new(Scope::new(Some(r.current_scope.clone())));
        r.current_scope = child_scope;
        r.define_pattern_bindings(&sib_pat, sib_src, false);
        assert_eq!(
            r.def_ids.read().unwrap().get(&sp(2, 3)),
            Some(&existing_p_id)
        );
        assert!(r.def_ids.read().unwrap().get(&sp(5, 6)).is_some());
        assert_ne!(r.def_ids.read().unwrap().get(&sp(5, 6)), Some(&outer_q_id));
    }

    #[test]
    fn test_v0510_resolve_naming_ident_and_colon_tilde_reset() {
        let mut r = Resolver::new(None);
        let sp = |lo, hi| Span::new(izel_span::BytePos(lo), izel_span::BytePos(hi), SourceId(0));
        let outer_y = r.next_id();
        r.current_scope.define("y".to_string(), sp(0, 1), outer_y);
        let src = "P { ~x: y, type: v, draw }";
        let tok = |kind, lo, hi| {
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: sp(lo, hi),
            })
        };
        let pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                tok(TokenKind::Ident, 0, 1),
                tok(TokenKind::OpenBrace, 2, 3),
                tok(TokenKind::Tilde, 4, 5),
                tok(TokenKind::Ident, 5, 6),
                tok(TokenKind::Colon, 6, 7),
                tok(TokenKind::Ident, 8, 9),
                tok(TokenKind::Comma, 9, 10),
                tok(TokenKind::Type, 11, 15),
                tok(TokenKind::Colon, 15, 16),
                tok(TokenKind::Ident, 17, 18),
                tok(TokenKind::Comma, 18, 19),
                tok(TokenKind::Draw, 20, 24),
                tok(TokenKind::CloseBrace, 25, 26),
            ],
        };
        r.current_scope = Arc::new(Scope::new(Some(r.current_scope.clone())));
        r.define_pattern_bindings(&pat, src, false);
        let defs = r.def_ids.read().unwrap();
        // `y` after `~x:` must be a fresh binding, NOT pinned to outer_y
        assert!(defs.get(&sp(8, 9)).is_some());
        assert_ne!(defs.get(&sp(8, 9)), Some(&outer_y));
        // `v` after `type:` and shorthand `draw` must be bound
        assert!(defs.get(&sp(17, 18)).is_some());
        assert!(defs.get(&sp(20, 24)).is_some());
    }

    #[test]
    fn test_v0520_comma_resets_tilde_in_struct_pattern() {
        use izel_lexer::Token;
        use izel_span::BytePos;
        let sid = SourceId(0);
        let sp = |a: u32, b: u32| Span::new(BytePos(a), BytePos(b), sid);
        let src = "P { ~, y }";
        let pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                SyntaxElement::Token(Token {
                    kind: TokenKind::Ident,
                    span: sp(0, 1),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::OpenBrace,
                    span: sp(2, 3),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Tilde,
                    span: sp(4, 5),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Comma,
                    span: sp(5, 6),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Ident,
                    span: sp(7, 8),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::CloseBrace,
                    span: sp(9, 10),
                }),
            ],
        };
        let mut r = Resolver::new(None);
        let outer_y = r.next_id();
        r.current_scope.define("y".to_string(), sp(0, 0), outer_y);
        r.define_pattern_bindings(&pat, src, false);
        let defs = r.def_ids.read().unwrap();
        assert!(defs.get(&sp(7, 8)).is_some());
        assert_ne!(defs.get(&sp(7, 8)), Some(&outer_y));
    }

    #[test]
    fn test_v0530_brace_resets_tilde_in_struct_pattern() {
        let src = "forge main() { let x = 1; branch p { ~Point { x } => x } }";
        let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if done {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let mut resolver = Resolver::new(None);
        resolver.resolve_source_file(&cst, src);
        // Inner `x` must get a fresh DefId distinct from outer `x` (tilde did not leak across `{`).
        let defs = resolver.def_ids.read().unwrap();
        let outer_x = src.find("let x").unwrap() + 4;
        let inner_x = src.find("{ x }").unwrap() + 2;
        let d_outer = defs.get(&Span::new(
            izel_span::BytePos(outer_x as u32),
            izel_span::BytePos((outer_x + 1) as u32),
            SourceId(0),
        ));
        let d_inner = defs.get(&Span::new(
            izel_span::BytePos(inner_x as u32),
            izel_span::BytePos((inner_x + 1) as u32),
            SourceId(0),
        ));
        assert!(d_outer.is_some() && d_inner.is_some());
        assert_ne!(d_outer, d_inner);
    }

    #[test]
    fn test_v0540_paren_resets_tilde_in_pattern() {
        let src = "forge main(x: int) { let a = 1; branch x { ~Some(a) => a } }";
        let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if done {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let mut resolver = Resolver::new(None);
        resolver.resolve_source_file(&cst, src);
        let defs = resolver.def_ids.read().unwrap();
        let outer_a = src.find("let a").unwrap() + 4;
        let inner_a = src.find("Some(a)").unwrap() + 5;
        let d_outer = defs.get(&Span::new(
            izel_span::BytePos(outer_a as u32),
            izel_span::BytePos((outer_a + 1) as u32),
            SourceId(0),
        ));
        let d_inner = defs.get(&Span::new(
            izel_span::BytePos(inner_a as u32),
            izel_span::BytePos((inner_a + 1) as u32),
            SourceId(0),
        ));
        assert!(d_outer.is_some() && d_inner.is_some());
        assert_ne!(d_outer, d_inner);
    }

    #[test]
    fn test_v0560_struct_pattern_nested_constructors_not_bound_as_locals() {
        let src = "forge f(v: int) -> int { branch v { Outer { inner: Inner { x }, tup: Pair(y), q: Mod::Val } => x + y, _ => 0 } }";
        let mut lex = izel_lexer::Lexer::new(src, SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if done {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let mut resolver = Resolver::new(None);
        resolver.resolve_source_file(&cst, src);
        let defs = resolver.def_ids.read().unwrap();
        for ctor in ["Inner", "Pair", "Mod", "Val"] {
            let pos = src.find(ctor).unwrap();
            let sp = Span::new(
                izel_span::BytePos(pos as u32),
                izel_span::BytePos((pos + ctor.len()) as u32),
                SourceId(0),
            );
            assert!(
                !defs.contains_key(&sp),
                "constructor '{ctor}' should not be bound as a local variable"
            );
        }
        // v0.57.0: flattened CST node at brace_depth > 0 with inline Mod::Val
        let flat_src = "{ a: Mod::Val, b }";
        let mk = |needle: &str, kind: TokenKind| {
            let lo = flat_src.find(needle).unwrap() as u32;
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: Span::new(
                    izel_span::BytePos(lo),
                    izel_span::BytePos(lo + needle.len() as u32),
                    SourceId(0),
                ),
            })
        };
        let flat_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                mk("{", TokenKind::OpenBrace),
                mk("a", TokenKind::Ident),
                mk(":", TokenKind::Colon),
                mk("Mod", TokenKind::Ident),
                mk("::", TokenKind::DoubleColon),
                mk("Val", TokenKind::Ident),
                mk(",", TokenKind::Comma),
                mk("b", TokenKind::Ident),
                mk("}", TokenKind::CloseBrace),
            ],
        };
        let mut r2 = Resolver::new(None);
        r2.define_pattern_bindings(&flat_pat, flat_src, false);
        assert!(r2.current_scope.resolve("b").is_some());
        assert!(r2.current_scope.resolve("Mod").is_none());
        assert!(r2.current_scope.resolve("Val").is_none());
    }

    #[test]
    fn test_v0590_let_rhs_tilde_does_not_leak_and_contextual_idents() {
        let src =
            "forge f(next: i32) { let x = 1\n let x = ~next\n } ward type { draw type::next }";
        let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let mut resolver = Resolver::new(None);
        resolver.resolve_node(&cst, src);
        let defs = lock_read(&resolver.def_ids);
        let first_x = src.find("let x = 1").unwrap() + 4;
        let second_x = src.find("let x = ~next").unwrap() + 4;
        let id1 = defs.get(&Span::new(
            izel_span::BytePos(first_x as u32),
            izel_span::BytePos((first_x + 1) as u32),
            SourceId(0),
        ));
        let id2 = defs.get(&Span::new(
            izel_span::BytePos(second_x as u32),
            izel_span::BytePos((second_x + 1) as u32),
            SourceId(0),
        ));
        assert_ne!(id1, id2, "let x = ~next must create a new shadowed binding");
    }

    #[test]
    fn test_v0600_contextual_keyword_resolution_and_latches() {
        use izel_lexer::Token;
        use izel_span::{BytePos, SourceId};
        let sp = |a: u32, b: u32| Span::new(BytePos(a), BytePos(b), SourceId(0));

        let src = r#"
shape next { a: int }
impl next {
    forge f() -> int {
        let next = 1;
        zone next {
            let b = bind |next| { next };
            give next;
        }
    }
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let mut resolver = Resolver::new(None);
        resolver.resolve_node(&cst, src);
        assert!(!resolver.def_ids.read().unwrap().is_empty());

        // Synthetic NamedDecl with duplicate keyword token exercises `defined` latch.
        let dup_node = SyntaxNode::new(
            NodeKind::ShapeDecl,
            vec![
                SyntaxElement::Token(Token {
                    kind: TokenKind::Shape,
                    span: sp(0, 5),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Ident,
                    span: sp(6, 7),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Shape,
                    span: sp(8, 13),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Ident,
                    span: sp(14, 15),
                }),
            ],
        );
        let mut r2 = Resolver::new(None);
        r2.resolve_named_decl(&dup_node, TokenKind::Shape, "shape A shape B");
        assert!(r2.def_ids.read().unwrap().contains_key(&sp(6, 7)));
        assert!(!r2.def_ids.read().unwrap().contains_key(&sp(14, 15)));

        // Synthetic DrawDecl with naming ident before `draw` keyword is ignored.
        let pre_draw = SyntaxNode::new(
            NodeKind::DrawDecl,
            vec![
                SyntaxElement::Token(Token {
                    kind: TokenKind::Ident,
                    span: sp(0, 3),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Draw,
                    span: sp(4, 8),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Ident,
                    span: sp(9, 12),
                }),
            ],
        );
        let mut r3 = Resolver::new(None);
        r3.resolve_draw_decl(&pre_draw, "pre draw foo");
    }

    #[test]
    fn test_v0610_bind_expr_typed_params_resolve_type_not_local() {
        let src =
            "shape MyType { v: i64 }\nforge main() { let f = bind |x: MyType, y: Missing| x; }\n";
        let cst = parse_cst(src);
        let mut resolver = Resolver::new(None);
        resolver.resolve_node(&cst, src);
        let my_type_decl_pos = src.find("MyType").unwrap();
        let my_type_use_pos = src.rfind("MyType").unwrap();
        let decl_id = resolver
            .def_ids
            .read()
            .unwrap()
            .get(&izel_span::Span::new(
                izel_span::BytePos(my_type_decl_pos as u32),
                izel_span::BytePos((my_type_decl_pos + 6) as u32),
                izel_span::SourceId(0),
            ))
            .copied();
        let use_id = resolver
            .def_ids
            .read()
            .unwrap()
            .get(&izel_span::Span::new(
                izel_span::BytePos(my_type_use_pos as u32),
                izel_span::BytePos((my_type_use_pos + 6) as u32),
                izel_span::SourceId(0),
            ))
            .copied();
        assert!(decl_id.is_some());
        assert_eq!(decl_id, use_id);

        // Out-of-bounds token span inside BindExpr params is safely ignored.
        let mk_span = |a: u32, b: u32| {
            izel_span::Span::new(
                izel_span::BytePos(a),
                izel_span::BytePos(b),
                izel_span::SourceId(0),
            )
        };
        let oob_bind = SyntaxNode::new(
            NodeKind::BindExpr,
            vec![
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Bar,
                    span: mk_span(0, 1),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Ident,
                    span: mk_span(999, 1005),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Bar,
                    span: mk_span(1, 2),
                }),
            ],
        );
        resolver.resolve_bind_expr(&oob_bind, src);
    }

    #[test]
    fn test_v0620_bind_expr_generic_and_tuple_type_params() {
        let src = "shape Map {}\nshape K {}\nshape V {}\nshape A {}\nshape B {}\nforge f() { let g = bind |m: Map<K, V>, p: (A, B), y: i64| y; }";
        let tree = parse_cst(src);
        let mut resolver = Resolver::new(None);
        resolver.resolve_node(&tree, src);
        let v_pos = src.find(", V>").unwrap() + 2;
        let b_pos = src.find(", B)").unwrap() + 2;
        let map = resolver.def_ids.read().unwrap();
        let k_pos = src.find("<K,").unwrap() + 1;
        assert!(map.keys().any(|s| s.lo.0 as usize == k_pos));
        assert!(map.keys().any(|s| s.lo.0 as usize == v_pos));
        assert!(map.keys().any(|s| s.lo.0 as usize == b_pos));
    }

    #[test]
    fn test_v0670_draw_non_module_leaf_does_not_merge_parent() {
        let sp = |lo, hi| {
            Span::new(
                izel_span::BytePos(lo),
                izel_span::BytePos(hi),
                izel_span::SourceId(0),
            )
        };
        let mut r = Resolver::new(None);
        let mod_scope = Arc::new(Scope::new(None));
        let bar_id = r.next_id();
        let baz_id = r.next_id();
        mod_scope.define("bar".to_string(), sp(0, 3), bar_id);
        mod_scope.define("baz".to_string(), sp(4, 7), baz_id);
        let mod_id = r.next_id();
        r.current_scope
            .define_module("foo".to_string(), sp(0, 3), mod_id, mod_scope);

        let src = "draw foo::bar;\n";
        let tree = parse_cst(src);
        r.resolve_node(&tree, src);
        assert!(r.current_scope.resolve_local("bar").is_some());
        assert!(r.current_scope.resolve_local("baz").is_none());

        // Non-final non-module segment (`draw foo::bar::sub`) and wildcard on non-module (`draw foo::bar::*`)
        let src2 = "draw foo::bar::sub;\n";
        let tree2 = parse_cst(src2);
        r.resolve_node(&tree2, src2);
        assert!(r.current_scope.resolve_local("baz").is_none());

        let src3 = "draw foo::bar::*;\n";
        let tree3 = parse_cst(src3);
        r.resolve_node(&tree3, src3);
        assert!(r.current_scope.resolve_local("baz").is_none());
    }

    #[test]
    fn test_v0680_draw_missing_module_and_none_module_scope() {
        // Case 1: module symbol with module_scope: None must not merge parent scope
        let mut resolver = Resolver::new(None);
        let parent_id = resolver.next_id();
        resolver
            .current_scope
            .define("secret".to_string(), Span::dummy(), parent_id);
        let broken_id = resolver.next_id();
        resolver.current_scope.symbols.write().unwrap().insert(
            "broken_mod".to_string(),
            Symbol {
                name: "broken_mod".to_string(),
                span: Span::dummy(),
                def_id: broken_id,
                is_module: true,
                module_scope: None,
            },
        );
        let src1 = "draw broken_mod;
";
        let cst1 = parse_cst(src1);
        resolver.resolve_node(&cst1, src1);

        // Case 2: unresolved draw segment must not inject an empty module stub into parent scope
        let mut resolver2 = Resolver::new(None);
        let pkg_scope = Arc::new(Scope::new(None));
        let pkg_id = resolver2.next_id();
        resolver2.current_scope.define_module(
            "pkg".to_string(),
            Span::dummy(),
            pkg_id,
            pkg_scope.clone(),
        );
        let src2 = "draw pkg::nonexistent;
";
        let cst2 = parse_cst(src2);
        resolver2.resolve_node(&cst2, src2);
        assert!(
            pkg_scope.resolve_local("nonexistent").is_none(),
            "unresolved draw must not mutate parent scope with an empty stub"
        );
    }

    #[test]
    fn test_v0710_canonical_module_cache_avoids_cross_dir_collision() {
        let root = std::env::temp_dir().join(format!("izel_resolve_v0710_{}", std::process::id()));
        let dir_a = root.join("a");
        let dir_b = root.join("b");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        std::fs::write(
            dir_a.join("helper.iz"),
            "forge from_a() -> i32 { give 1 }\n",
        )
        .unwrap();
        std::fs::write(
            dir_b.join("helper.iz"),
            "forge from_b() -> i32 { give 2 }\n",
        )
        .unwrap();

        let mut resolver = Resolver::new(Some(dir_a.clone()));
        let scope_a1 = resolver.load_module("helper").expect("load a/helper.iz");
        let scope_a2 = resolver.load_module("helper").expect("cached a/helper.iz");
        assert!(Arc::ptr_eq(&scope_a1, &scope_a2));
        assert!(scope_a1.resolve_local("from_a").is_some());
        assert!(scope_a1.resolve_local("from_b").is_none());

        resolver.base_path = Some(dir_b);
        let scope_b = resolver.load_module("helper").expect("load b/helper.iz");
        assert!(!Arc::ptr_eq(&scope_a1, &scope_b));
        assert!(scope_b.resolve_local("from_b").is_some());
        assert!(scope_b.resolve_local("from_a").is_none());

        let _ = std::fs::remove_dir_all(&root);

        // Cover load_module_with_path returning canonical == None via virtual root_scope module
        let mut v_resolver = Resolver::new(Some(std::env::temp_dir()));
        let parent_scope = Arc::new(Scope::new(None));
        let virt_leaf_scope = Arc::new(Scope::new(None));
        let id1 = v_resolver.next_id();
        v_resolver.root_scope.define_module(
            "virt_pkg".to_string(),
            Span::dummy(),
            id1,
            parent_scope,
        );
        let id2 = v_resolver.next_id();
        v_resolver.root_scope.define_module(
            "virt_pkg/leaf".to_string(),
            Span::dummy(),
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
}
