#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use izel_diagnostics::{Diagnostic, Fixit, TextEdit};
use izel_lexer::{Lexer, TokenKind};
use izel_parser::ast;
use izel_span::{BytePos, SourceId, Span};
use std::collections::HashSet;

/// A static analysis lint pass.
pub trait Lint<AST> {
    fn name(&self) -> &str;
    fn check(&self, ast: &AST, context: &mut LintContext);
}

/// Context for reporting lint diagnostics.
pub struct LintContext {
    pub diagnostics: Vec<Diagnostic>,
}

impl Default for LintContext {
    fn default() -> Self {
        Self::new()
    }
}

impl LintContext {
    pub fn new() -> Self {
        Self {
            diagnostics: Vec::new(),
        }
    }

    pub fn report(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }
}

/// Manages the execution of multiple lints.
pub struct LintManager<AST> {
    pub lints: Vec<Box<dyn Lint<AST>>>,
}

impl<AST> Default for LintManager<AST> {
    fn default() -> Self {
        Self::new()
    }
}

impl<AST> LintManager<AST> {
    pub fn new() -> Self {
        Self { lints: Vec::new() }
    }

    pub fn add<L: 'static + Lint<AST>>(&mut self, lint: L) {
        self.lints.push(Box::new(lint));
    }

    pub fn run(&self, ast: &AST) -> Vec<Diagnostic> {
        let mut context = LintContext::new();
        for lint in &self.lints {
            lint.check(ast, &mut context);
        }
        context.diagnostics
    }
}

/// Recursively visit all items in a module, descending into `ward`, `dual`, `impl`, and `weave` containers.
fn visit_items(items: &[ast::Item], f: &mut impl FnMut(&ast::Item)) {
    for item in items {
        f(item);
        match item {
            ast::Item::Ward(w) => visit_items(&w.items, f),
            ast::Item::Dual(d) => visit_items(&d.items, f),
            ast::Item::Impl(imp) => visit_items(&imp.items, f),
            ast::Item::Bridge(b) => visit_items(&b.items, f),
            ast::Item::Weave(w) => {
                for m in &w.methods {
                    f(&ast::Item::Forge(m.clone()));
                }
            }
            _ => {}
        }
    }
}

/// Collect all identifier names referenced within a type annotation (recursively).
fn collect_type_idents(ty: &ast::Type, out: &mut HashSet<String>) {
    match ty {
        ast::Type::Prim(name) => {
            out.insert(name.clone());
        }
        ast::Type::Path(segs, generics) => {
            for s in segs {
                out.insert(s.clone());
            }
            for g in generics {
                collect_generic_arg_idents(g, out);
            }
        }
        ast::Type::Optional(inner)
        | ast::Type::Cascade(inner)
        | ast::Type::Pointer(inner, _)
        | ast::Type::Slice(inner) => {
            collect_type_idents(inner, out);
        }
        ast::Type::Witness(arg) => {
            collect_generic_arg_idents(arg, out);
        }
        ast::Type::Function { params, ret, .. } => {
            for p in params {
                collect_type_idents(p, out);
            }
            collect_type_idents(ret, out);
        }
        ast::Type::SelfType | ast::Type::Error => {}
    }
}

/// Collect all identifier names referenced within a generic argument.
fn collect_generic_arg_idents(arg: &ast::GenericArg, out: &mut HashSet<String>) {
    match arg {
        ast::GenericArg::Type(t) => collect_type_idents(t, out),
        ast::GenericArg::Expr(e) => collect_expr_idents(e, out),
    }
}

/// Collect all type/variant path identifiers referenced within a pattern (recursively).
fn collect_pattern_idents(pat: &ast::Pattern, out: &mut HashSet<String>) {
    match pat {
        ast::Pattern::Variant(name, subs) => {
            out.insert(name.clone());
            for seg in name.split("::") {
                if !seg.is_empty() {
                    out.insert(seg.to_string());
                }
            }
            for s in subs {
                collect_pattern_idents(s, out);
            }
        }
        ast::Pattern::Struct { path, fields } => {
            collect_type_idents(path, out);
            for (_, p) in fields {
                collect_pattern_idents(p, out);
            }
        }
        ast::Pattern::Tuple(subs) | ast::Pattern::Slice(subs) | ast::Pattern::Or(subs) => {
            for s in subs {
                collect_pattern_idents(s, out);
            }
        }
        ast::Pattern::Ident(_, _, _)
        | ast::Pattern::Literal(_)
        | ast::Pattern::Rest(_)
        | ast::Pattern::Wildcard => {}
    }
}

/// Collect all identifier names referenced within an expression (recursively).
fn collect_expr_idents(expr: &ast::Expr, out: &mut HashSet<String>) {
    match expr {
        ast::Expr::Ident(name, _) => {
            out.insert(name.clone());
        }
        ast::Expr::Path(segs, generics) => {
            for s in segs {
                out.insert(s.clone());
            }
            for g in generics {
                collect_generic_arg_idents(g, out);
            }
        }
        ast::Expr::Binary(_, lhs, rhs) => {
            collect_expr_idents(lhs, out);
            collect_expr_idents(rhs, out);
        }
        ast::Expr::Unary(_, inner)
        | ast::Expr::Return(inner)
        | ast::Expr::Raw(inner)
        | ast::Expr::Tide(inner) => {
            collect_expr_idents(inner, out);
        }
        ast::Expr::Cast(inner, ty) => {
            collect_expr_idents(inner, out);
            collect_type_idents(ty, out);
        }
        ast::Expr::Call(callee, args) => {
            collect_expr_idents(callee, out);
            for a in args {
                collect_expr_idents(&a.value, out);
            }
        }
        ast::Expr::Member(receiver, _, _) => {
            collect_expr_idents(receiver, out);
        }
        ast::Expr::Index(base, index) => {
            collect_expr_idents(base, out);
            collect_expr_idents(index, out);
        }
        ast::Expr::Given {
            cond,
            then_block,
            else_expr,
        } => {
            collect_expr_idents(cond, out);
            collect_block_idents(then_block, out);
            if let Some(el) = else_expr {
                collect_expr_idents(el, out);
            }
        }
        ast::Expr::While { cond, body } => {
            collect_expr_idents(cond, out);
            collect_block_idents(body, out);
        }
        ast::Expr::Each { iter, body, .. } => {
            collect_expr_idents(iter, out);
            collect_block_idents(body, out);
        }
        ast::Expr::Loop(body) | ast::Expr::Block(body) | ast::Expr::Zone { body, .. } => {
            collect_block_idents(body, out);
        }
        ast::Expr::Branch { target, arms } => {
            collect_expr_idents(target, out);
            for arm in arms {
                collect_pattern_idents(&arm.pattern, out);
                if let Some(guard) = &arm.guard {
                    collect_expr_idents(guard, out);
                }
                collect_expr_idents(&arm.body, out);
            }
        }
        ast::Expr::StructLiteral { path, fields } => {
            collect_type_idents(path, out);
            for (_, v) in fields {
                collect_expr_idents(v, out);
            }
        }
        ast::Expr::Bind { params, body } => {
            let mut inner = HashSet::new();
            collect_expr_idents(body, &mut inner);
            for p in params {
                inner.remove(p);
            }
            out.extend(inner);
        }
        ast::Expr::Cascade { expr, context } => {
            collect_expr_idents(expr, out);
            if let Some(ctx) = context {
                collect_expr_idents(ctx, out);
            }
        }
        ast::Expr::Seek {
            body, catch_body, ..
        } => {
            collect_block_idents(body, out);
            if let Some(cb) = catch_body {
                collect_block_idents(cb, out);
            }
        }
        ast::Expr::Array(elems) => {
            for e in elems {
                collect_expr_idents(e, out);
            }
        }
        ast::Expr::ArrayRepeat(val, count) => {
            collect_expr_idents(val, out);
            collect_expr_idents(count, out);
        }
        ast::Expr::WitnessNew(arg) => {
            collect_generic_arg_idents(arg, out);
        }
        ast::Expr::Literal(_) | ast::Expr::Next | ast::Expr::Break => {}
    }
}

/// Collect all identifier names referenced within a block (recursively).
fn collect_block_idents(block: &ast::Block, out: &mut HashSet<String>) {
    for stmt in &block.stmts {
        match stmt {
            ast::Stmt::Expr(expr) => collect_expr_idents(expr, out),
            ast::Stmt::Let { pat, ty, init, .. } => {
                collect_pattern_idents(pat, out);
                if let Some(t) = ty {
                    collect_type_idents(t, out);
                }
                if let Some(expr) = init {
                    collect_expr_idents(expr, out);
                }
            }
            ast::Stmt::Assign { target, expr, .. } => {
                collect_expr_idents(target, out);
                collect_expr_idents(expr, out);
            }
        }
    }
    if let Some(expr) = &block.expr {
        collect_expr_idents(expr, out);
    }
}

/// Collect called function/method names and effectful constructs inside a block.
fn collect_block_calls(
    block: &ast::Block,
    calls: &mut HashSet<String>,
    has_zone: &mut bool,
    has_raw: &mut bool,
) {
    fn visit_expr(
        expr: &ast::Expr,
        calls: &mut HashSet<String>,
        has_zone: &mut bool,
        has_raw: &mut bool,
    ) {
        match expr {
            ast::Expr::Call(callee, args) => {
                match callee.as_ref() {
                    ast::Expr::Ident(name, _) => {
                        calls.insert(name.clone());
                    }
                    ast::Expr::Path(segs, _) => {
                        if segs.len() >= 2 {
                            calls.insert(segs.join("::"));
                        } else if let Some(last) = segs.last() {
                            calls.insert(last.clone());
                        }
                    }
                    ast::Expr::Member(recv, method, _) => {
                        calls.insert(format!(".{}", method));
                        visit_expr(recv, calls, has_zone, has_raw);
                    }
                    other => visit_expr(other, calls, has_zone, has_raw),
                }
                for a in args {
                    visit_expr(&a.value, calls, has_zone, has_raw);
                }
            }
            ast::Expr::Member(recv, _, _) => visit_expr(recv, calls, has_zone, has_raw),
            ast::Expr::Zone { body, .. } => {
                *has_zone = true;
                collect_block_calls(body, calls, has_zone, has_raw);
            }
            ast::Expr::Raw(inner) => {
                *has_raw = true;
                visit_expr(inner, calls, has_zone, has_raw);
            }
            ast::Expr::Binary(_, l, r) => {
                visit_expr(l, calls, has_zone, has_raw);
                visit_expr(r, calls, has_zone, has_raw);
            }
            ast::Expr::Unary(_, e)
            | ast::Expr::Return(e)
            | ast::Expr::Tide(e)
            | ast::Expr::Cast(e, _) => {
                visit_expr(e, calls, has_zone, has_raw);
            }
            ast::Expr::Index(base, index) => {
                visit_expr(base, calls, has_zone, has_raw);
                visit_expr(index, calls, has_zone, has_raw);
            }
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => {
                visit_expr(cond, calls, has_zone, has_raw);
                collect_block_calls(then_block, calls, has_zone, has_raw);
                if let Some(el) = else_expr {
                    visit_expr(el, calls, has_zone, has_raw);
                }
            }
            ast::Expr::While { cond, body } => {
                visit_expr(cond, calls, has_zone, has_raw);
                collect_block_calls(body, calls, has_zone, has_raw);
            }
            ast::Expr::Each { iter, body, .. } => {
                visit_expr(iter, calls, has_zone, has_raw);
                collect_block_calls(body, calls, has_zone, has_raw);
            }
            ast::Expr::Loop(body) | ast::Expr::Block(body) => {
                collect_block_calls(body, calls, has_zone, has_raw);
            }
            ast::Expr::Branch { target, arms } => {
                visit_expr(target, calls, has_zone, has_raw);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        visit_expr(g, calls, has_zone, has_raw);
                    }
                    visit_expr(&arm.body, calls, has_zone, has_raw);
                }
            }
            ast::Expr::StructLiteral { fields, .. } => {
                for (_, e) in fields {
                    visit_expr(e, calls, has_zone, has_raw);
                }
            }
            ast::Expr::Bind { body, .. } => {
                visit_expr(body, calls, has_zone, has_raw);
            }
            ast::Expr::Cascade { expr, context } => {
                visit_expr(expr, calls, has_zone, has_raw);
                if let Some(ctx) = context {
                    visit_expr(ctx, calls, has_zone, has_raw);
                }
            }
            ast::Expr::Seek {
                body, catch_body, ..
            } => {
                collect_block_calls(body, calls, has_zone, has_raw);
                if let Some(cb) = catch_body {
                    collect_block_calls(cb, calls, has_zone, has_raw);
                }
            }
            ast::Expr::Literal(_)
            | ast::Expr::Ident(_, _)
            | ast::Expr::Path(_, _)
            | ast::Expr::Next
            | ast::Expr::Break
            | ast::Expr::WitnessNew(_) => {}
            ast::Expr::Array(elems) => {
                for e in elems {
                    visit_expr(e, calls, has_zone, has_raw);
                }
            }
            ast::Expr::ArrayRepeat(val, count) => {
                visit_expr(val, calls, has_zone, has_raw);
                visit_expr(count, calls, has_zone, has_raw);
            }
        }
    }

    for stmt in &block.stmts {
        match stmt {
            ast::Stmt::Expr(e) => visit_expr(e, calls, has_zone, has_raw),
            ast::Stmt::Let { init: Some(e), .. } => {
                visit_expr(e, calls, has_zone, has_raw);
            }
            ast::Stmt::Let { init: None, .. } => {}
            ast::Stmt::Assign { target, expr, .. } => {
                visit_expr(target, calls, has_zone, has_raw);
                visit_expr(expr, calls, has_zone, has_raw);
            }
        }
    }
    if let Some(e) = &block.expr {
        visit_expr(e, calls, has_zone, has_raw);
    }
}

/// Convert a camelCase or PascalCase identifier into snake_case.
pub fn to_snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let mut prev_is_lower_or_digit = false;
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            if prev_is_lower_or_digit {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_is_lower_or_digit = false;
        } else {
            out.push(ch);
            prev_is_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

/// An example lint that does nothing (can be expanded).
pub struct NoOpLint;

impl<AST> Lint<AST> for NoOpLint {
    fn name(&self) -> &str {
        "no_op"
    }

    fn check(&self, _ast: &AST, _context: &mut LintContext) {}
}

/// Reports non-snake_case `forge` names across modules, wards, and duals (`W0001`).
pub struct SnakeCaseForgeLint;

impl Lint<ast::Module> for SnakeCaseForgeLint {
    fn name(&self) -> &str {
        "snake_case_forge"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if f.name.chars().any(|c| c.is_ascii_uppercase()) {
                    context.report(
                        izel_diagnostics::warning_with_code(
                            "W0001",
                            format!("forge '{}' should use snake_case naming", f.name),
                        )
                        .with_labels(vec![
                            izel_diagnostics::primary_label(
                                f.name_span,
                                format!("consider renaming to '{}'", to_snake_case(&f.name)),
                            ),
                        ]),
                    );
                }
            }
        });
    }
}

/// Reports `forge` definitions with an empty body block (`W0002`).
pub struct EmptyForgeBodyLint;

impl Lint<ast::Module> for EmptyForgeBodyLint {
    fn name(&self) -> &str {
        "empty_forge_body"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if let Some(body) = &f.body {
                    if body.stmts.is_empty() && body.expr.is_none() {
                        context.report(
                            izel_diagnostics::warning_with_code(
                                "W0002",
                                format!("forge '{}' has an empty body", f.name),
                            )
                            .with_labels(vec![
                                izel_diagnostics::primary_label(f.span, "empty forge body"),
                            ]),
                        );
                    }
                }
            }
        });
    }
}

/// Reports type declarations (`shape`, `scroll`, `weave`, `dual`) that do not start with an uppercase letter (`W0003`).
pub struct PascalCaseTypeLint;

impl Lint<ast::Module> for PascalCaseTypeLint {
    fn name(&self) -> &str {
        "pascal_case_type"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            let (kind, name, span) = match item {
                ast::Item::Shape(s) => ("shape", s.name.as_str(), s.span),
                ast::Item::Scroll(sc) => ("scroll", sc.name.as_str(), sc.span),
                ast::Item::Weave(w) => ("weave", w.name.as_str(), w.span),
                ast::Item::Dual(d) => ("dual", d.name.as_str(), d.span),
                _ => return,
            };
            if name.chars().next().is_some_and(|c| !c.is_ascii_uppercase()) {
                context.report(
                    izel_diagnostics::warning_with_code(
                        "W0003",
                        format!("{kind} '{name}' should use PascalCase naming"),
                    )
                    .with_labels(vec![izel_diagnostics::primary_label(
                        span,
                        "expected PascalCase identifier",
                    )]),
                );
            }
        });
    }
}

/// Reports duplicate parameter names in a `forge` signature (`W0004`).
pub struct DuplicateParamLint;

impl Lint<ast::Module> for DuplicateParamLint {
    fn name(&self) -> &str {
        "duplicate_param"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                let mut seen = HashSet::new();
                for p in &f.params {
                    if p.name != "_" && !seen.insert(p.name.as_str()) {
                        context.report(
                            izel_diagnostics::warning_with_code(
                                "W0004",
                                format!("forge '{}' has duplicate parameter '{}'", f.name, p.name),
                            )
                            .with_labels(vec![
                                izel_diagnostics::primary_label(p.span, "duplicate parameter"),
                            ]),
                        );
                    }
                }
            }
        });
    }
}

/// Reports empty `zone` blocks inside `forge` bodies (`W0005`).
pub struct EmptyZoneLint;

fn walk_block_stmts_and_exprs(
    block: &ast::Block,
    on_stmt: &mut impl FnMut(&ast::Stmt),
    on_expr: &mut impl FnMut(&ast::Expr),
) {
    for stmt in &block.stmts {
        on_stmt(stmt);
        match stmt {
            ast::Stmt::Expr(expr) => walk_expr_children(expr, on_stmt, on_expr),
            ast::Stmt::Let { init, .. } => {
                if let Some(expr) = init {
                    walk_expr_children(expr, on_stmt, on_expr);
                }
            }
            ast::Stmt::Assign { target, expr, .. } => {
                walk_expr_children(target, on_stmt, on_expr);
                walk_expr_children(expr, on_stmt, on_expr);
            }
        }
    }
    if let Some(expr) = &block.expr {
        walk_expr_children(expr, on_stmt, on_expr);
    }
}

fn walk_expr_children(
    expr: &ast::Expr,
    on_stmt: &mut impl FnMut(&ast::Stmt),
    on_expr: &mut impl FnMut(&ast::Expr),
) {
    on_expr(expr);
    match expr {
        ast::Expr::Zone { body, .. } | ast::Expr::Loop(body) | ast::Expr::Block(body) => {
            walk_block_stmts_and_exprs(body, on_stmt, on_expr)
        }
        ast::Expr::Given {
            cond,
            then_block,
            else_expr,
        } => {
            walk_expr_children(cond, on_stmt, on_expr);
            walk_block_stmts_and_exprs(then_block, on_stmt, on_expr);
            if let Some(el) = else_expr {
                walk_expr_children(el, on_stmt, on_expr);
            }
        }
        ast::Expr::While { cond, body } => {
            walk_expr_children(cond, on_stmt, on_expr);
            walk_block_stmts_and_exprs(body, on_stmt, on_expr);
        }
        ast::Expr::Each { iter, body, .. } => {
            walk_expr_children(iter, on_stmt, on_expr);
            walk_block_stmts_and_exprs(body, on_stmt, on_expr);
        }
        ast::Expr::Branch { target, arms } => {
            walk_expr_children(target, on_stmt, on_expr);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    walk_expr_children(guard, on_stmt, on_expr);
                }
                walk_expr_children(&arm.body, on_stmt, on_expr);
            }
        }
        ast::Expr::Binary(_, lhs, rhs) | ast::Expr::Index(lhs, rhs) => {
            walk_expr_children(lhs, on_stmt, on_expr);
            walk_expr_children(rhs, on_stmt, on_expr);
        }
        ast::Expr::Unary(_, inner)
        | ast::Expr::Member(inner, _, _)
        | ast::Expr::Raw(inner)
        | ast::Expr::Return(inner)
        | ast::Expr::Tide(inner)
        | ast::Expr::Cast(inner, _) => {
            walk_expr_children(inner, on_stmt, on_expr);
        }
        ast::Expr::Call(callee, args) => {
            walk_expr_children(callee, on_stmt, on_expr);
            for arg in args {
                walk_expr_children(&arg.value, on_stmt, on_expr);
            }
        }
        ast::Expr::Bind { body, .. } => {
            walk_expr_children(body, on_stmt, on_expr);
        }
        ast::Expr::StructLiteral { fields, .. } => {
            for (_, val) in fields {
                walk_expr_children(val, on_stmt, on_expr);
            }
        }
        ast::Expr::Cascade { expr, context } => {
            walk_expr_children(expr, on_stmt, on_expr);
            if let Some(ctx) = context {
                walk_expr_children(ctx, on_stmt, on_expr);
            }
        }
        ast::Expr::Seek {
            body, catch_body, ..
        } => {
            walk_block_stmts_and_exprs(body, on_stmt, on_expr);
            if let Some(cb) = catch_body {
                walk_block_stmts_and_exprs(cb, on_stmt, on_expr);
            }
        }
        ast::Expr::Literal(_)
        | ast::Expr::Ident(_, _)
        | ast::Expr::Path(_, _)
        | ast::Expr::Next
        | ast::Expr::Break
        | ast::Expr::WitnessNew(_) => {}
        ast::Expr::Array(elems) => {
            for e in elems {
                walk_expr_children(e, on_stmt, on_expr);
            }
        }
        ast::Expr::ArrayRepeat(val, count) => {
            walk_expr_children(val, on_stmt, on_expr);
            walk_expr_children(count, on_stmt, on_expr);
        }
    }
}

impl EmptyZoneLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        walk_block_stmts_and_exprs(block, &mut |_| {}, &mut |expr| {
            if let ast::Expr::Zone { name, body } = expr {
                if body.stmts.is_empty() && body.expr.is_none() {
                    context.report(izel_diagnostics::warning_with_code(
                        "W0005",
                        format!("zone '{name}' has an empty body"),
                    ));
                }
            }
        });
    }
}

impl Lint<ast::Module> for EmptyZoneLint {
    fn name(&self) -> &str {
        "empty_zone"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if let Some(body) = &f.body {
                    Self::check_block(body, context);
                }
            }
        });
    }
}

/// Reports redundant self-assignments (`x = x`) inside `forge` bodies (`W0006`).
pub struct SelfAssignLint;

impl SelfAssignLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        walk_block_stmts_and_exprs(
            block,
            &mut |stmt| {
                if let ast::Stmt::Assign {
                    target: ast::Expr::Ident(lhs, _),
                    expr: ast::Expr::Ident(rhs, _),
                    span,
                } = stmt
                {
                    if lhs == rhs {
                        context.report(
                            izel_diagnostics::warning_with_code(
                                "W0006",
                                format!("redundant self-assignment to '{lhs}'"),
                            )
                            .with_labels(vec![
                                izel_diagnostics::primary_label(*span, "redundant self-assignment"),
                            ]),
                        );
                    }
                }
            },
            &mut |_| {},
        );
    }
}

impl Lint<ast::Module> for SelfAssignLint {
    fn name(&self) -> &str {
        "self_assign"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if let Some(body) = &f.body {
                    Self::check_block(body, context);
                }
            }
        });
    }
}

/// Reports statements appearing after an unconditional `give` in a block (`W0007`).
pub struct UnreachableAfterGiveLint;

impl UnreachableAfterGiveLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        let mut saw_give = false;
        let mut reported_unreachable = false;
        for stmt in &block.stmts {
            if saw_give {
                context.report(izel_diagnostics::warning_with_code(
                    "W0007",
                    "unreachable statement after `give`",
                ));
                reported_unreachable = true;
                break;
            }
            match stmt {
                ast::Stmt::Expr(ast::Expr::Return(inner)) => {
                    Self::check_expr(inner, context);
                    saw_give = true;
                }
                ast::Stmt::Expr(e) => Self::check_expr(e, context),
                ast::Stmt::Let { init: Some(e), .. } => {
                    Self::check_expr(e, context);
                }
                ast::Stmt::Assign { target, expr, .. } => {
                    Self::check_expr(target, context);
                    Self::check_expr(expr, context);
                }
                _ => {}
            }
        }
        if let Some(tail) = &block.expr {
            if saw_give {
                if !reported_unreachable {
                    context.report(izel_diagnostics::warning_with_code(
                        "W0007",
                        "unreachable statement after `give`",
                    ));
                }
            } else {
                Self::check_expr(tail, context);
            }
        }
    }

    fn check_expr(expr: &ast::Expr, context: &mut LintContext) {
        match expr {
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => {
                Self::check_expr(cond, context);
                Self::check_block(then_block, context);
                if let Some(el) = else_expr {
                    Self::check_expr(el, context);
                }
            }
            ast::Expr::While { cond, body } => {
                Self::check_expr(cond, context);
                Self::check_block(body, context);
            }
            ast::Expr::Each { iter, body, .. } => {
                Self::check_expr(iter, context);
                Self::check_block(body, context);
            }
            ast::Expr::Loop(body) | ast::Expr::Zone { body, .. } | ast::Expr::Block(body) => {
                Self::check_block(body, context);
            }
            ast::Expr::Branch { target, arms } => {
                Self::check_expr(target, context);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        Self::check_expr(g, context);
                    }
                    Self::check_expr(&arm.body, context);
                }
            }
            ast::Expr::Seek {
                body, catch_body, ..
            } => {
                Self::check_block(body, context);
                if let Some(cb) = catch_body {
                    Self::check_block(cb, context);
                }
            }
            ast::Expr::Call(callee, args) => {
                Self::check_expr(callee, context);
                for arg in args {
                    Self::check_expr(&arg.value, context);
                }
            }
            ast::Expr::Binary(_, lhs, rhs) => {
                Self::check_expr(lhs, context);
                Self::check_expr(rhs, context);
            }
            ast::Expr::Unary(_, inner)
            | ast::Expr::Return(inner)
            | ast::Expr::Raw(inner)
            | ast::Expr::Tide(inner)
            | ast::Expr::Cast(inner, _)
            | ast::Expr::Bind { body: inner, .. }
            | ast::Expr::Member(inner, _, _) => {
                Self::check_expr(inner, context);
            }
            ast::Expr::Cascade { expr, context: ctx } => {
                Self::check_expr(expr, context);
                if let Some(c) = ctx {
                    Self::check_expr(c, context);
                }
            }
            ast::Expr::Index(base, idx) => {
                Self::check_expr(base, context);
                Self::check_expr(idx, context);
            }
            ast::Expr::StructLiteral { fields, .. } => {
                for (_, val) in fields {
                    Self::check_expr(val, context);
                }
            }
            ast::Expr::Array(elems) => {
                for elem in elems {
                    Self::check_expr(elem, context);
                }
            }
            ast::Expr::ArrayRepeat(val, count) => {
                Self::check_expr(val, context);
                Self::check_expr(count, context);
            }
            _ => {}
        }
    }
}

impl Lint<ast::Module> for UnreachableAfterGiveLint {
    fn name(&self) -> &str {
        "unreachable_after_give"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if let Some(body) = &f.body {
                    Self::check_block(body, context);
                }
            }
        });
    }
}

/// Reports redundant comparisons with boolean literals (`x == true`, `flag != false`) (`W0008`).
pub struct BooleanComparisonLint;

impl BooleanComparisonLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        for stmt in &block.stmts {
            match stmt {
                ast::Stmt::Expr(expr) => {
                    Self::check_expr(expr, context);
                }
                ast::Stmt::Assign { target, expr, .. } => {
                    Self::check_expr(target, context);
                    Self::check_expr(expr, context);
                }
                ast::Stmt::Let {
                    init: Some(expr), ..
                } => Self::check_expr(expr, context),
                ast::Stmt::Let { init: None, .. } => {}
            }
        }
        if let Some(expr) = &block.expr {
            Self::check_expr(expr, context);
        }
    }

    fn check_expr(expr: &ast::Expr, context: &mut LintContext) {
        match expr {
            ast::Expr::Binary(op, lhs, rhs) => {
                if matches!(op, ast::BinaryOp::Eq | ast::BinaryOp::Ne) {
                    if let ast::Expr::Literal(ast::Literal::Bool(b)) = lhs.as_ref() {
                        context.report(izel_diagnostics::warning_with_code(
                            "W0008",
                            format!("redundant comparison with boolean literal '{b}'"),
                        ));
                    } else if let ast::Expr::Literal(ast::Literal::Bool(b)) = rhs.as_ref() {
                        context.report(izel_diagnostics::warning_with_code(
                            "W0008",
                            format!("redundant comparison with boolean literal '{b}'"),
                        ));
                    }
                }
                Self::check_expr(lhs, context);
                Self::check_expr(rhs, context);
            }
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => {
                Self::check_expr(cond, context);
                Self::check_block(then_block, context);
                if let Some(el) = else_expr {
                    Self::check_expr(el, context);
                }
            }
            ast::Expr::While { cond, body } => {
                Self::check_expr(cond, context);
                Self::check_block(body, context);
            }
            ast::Expr::Return(inner)
            | ast::Expr::Unary(_, inner)
            | ast::Expr::Raw(inner)
            | ast::Expr::Tide(inner)
            | ast::Expr::Cast(inner, _)
            | ast::Expr::Bind { body: inner, .. } => {
                Self::check_expr(inner, context);
            }
            ast::Expr::Cascade { expr, context: ctx } => {
                Self::check_expr(expr, context);
                if let Some(c) = ctx {
                    Self::check_expr(c, context);
                }
            }
            ast::Expr::Loop(body) | ast::Expr::Zone { body, .. } | ast::Expr::Block(body) => {
                Self::check_block(body, context);
            }
            ast::Expr::Each { iter, body, .. } => {
                Self::check_expr(iter, context);
                Self::check_block(body, context);
            }
            ast::Expr::Branch { target, arms } => {
                Self::check_expr(target, context);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        Self::check_expr(g, context);
                    }
                    Self::check_expr(&arm.body, context);
                }
            }
            ast::Expr::Call(callee, args) => {
                Self::check_expr(callee, context);
                for arg in args {
                    Self::check_expr(&arg.value, context);
                }
            }
            ast::Expr::Seek {
                body, catch_body, ..
            } => {
                Self::check_block(body, context);
                if let Some(cb) = catch_body {
                    Self::check_block(cb, context);
                }
            }
            ast::Expr::Member(inner, _, _) => Self::check_expr(inner, context),
            ast::Expr::Index(base, idx) => {
                Self::check_expr(base, context);
                Self::check_expr(idx, context);
            }
            ast::Expr::StructLiteral { fields, .. } => {
                for (_, val) in fields {
                    Self::check_expr(val, context);
                }
            }
            ast::Expr::Array(elems) => {
                for elem in elems {
                    Self::check_expr(elem, context);
                }
            }
            ast::Expr::ArrayRepeat(val, count) => {
                Self::check_expr(val, context);
                Self::check_expr(count, context);
            }
            _ => {}
        }
    }
}

impl Lint<ast::Module> for BooleanComparisonLint {
    fn name(&self) -> &str {
        "boolean_comparison"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if let Some(body) = &f.body {
                    Self::check_block(body, context);
                }
            }
        });
    }
}

/// Reports local `let` bindings that are never referenced in their enclosing block (`W0009`).
pub struct UnusedVariableLint;

impl UnusedVariableLint {
    fn collect_pattern_bindings(pat: &ast::Pattern, out: &mut Vec<(String, Span)>) {
        match pat {
            ast::Pattern::Ident(name, _, span) => {
                if !out.iter().any(|(n, _)| n == name) {
                    out.push((name.clone(), *span));
                }
            }
            ast::Pattern::Tuple(pats)
            | ast::Pattern::Slice(pats)
            | ast::Pattern::Or(pats)
            | ast::Pattern::Variant(_, pats) => {
                for p in pats {
                    Self::collect_pattern_bindings(p, out);
                }
            }
            ast::Pattern::Struct { fields, .. } => {
                for (_, p) in fields {
                    Self::collect_pattern_bindings(p, out);
                }
            }
            _ => {}
        }
    }

    fn find_unused_in_block(block: &ast::Block, out: &mut Vec<(String, Span)>) {
        for (idx, stmt) in block.stmts.iter().enumerate() {
            if let ast::Stmt::Let { pat, .. } = stmt {
                let mut bindings = Vec::new();
                Self::collect_pattern_bindings(pat, &mut bindings);
                for (name, span) in bindings {
                    if !name.starts_with('_') {
                        let mut used = HashSet::new();
                        let mut shadowed = false;
                        for later in &block.stmts[idx + 1..] {
                            match later {
                                ast::Stmt::Expr(e) => collect_expr_idents(e, &mut used),
                                ast::Stmt::Let { pat, init, .. } => {
                                    if let Some(e) = init {
                                        collect_expr_idents(e, &mut used);
                                    }
                                    let mut later_bindings = Vec::new();
                                    Self::collect_pattern_bindings(pat, &mut later_bindings);
                                    if later_bindings.iter().any(|(n, _)| n == &name) {
                                        shadowed = true;
                                        break;
                                    }
                                }
                                ast::Stmt::Assign { target, expr, .. } => {
                                    // Reading a variable on RHS or indexing/field-accessing it counts as a use.
                                    collect_expr_idents(expr, &mut used);
                                    if !matches!(target, ast::Expr::Ident(t, _) if t == &name) {
                                        collect_expr_idents(target, &mut used);
                                    }
                                }
                            }
                        }
                        if !shadowed {
                            if let Some(tail) = &block.expr {
                                collect_expr_idents(tail, &mut used);
                            }
                        }
                        if !used.contains(&name) {
                            out.push((name, span));
                        }
                    }
                }
            }
            // Recurse into nested blocks
            match stmt {
                ast::Stmt::Expr(e) => {
                    Self::find_unused_in_expr(e, out);
                }
                ast::Stmt::Assign { target, expr, .. } => {
                    Self::find_unused_in_expr(target, out);
                    Self::find_unused_in_expr(expr, out);
                }
                ast::Stmt::Let { init: Some(e), .. } => Self::find_unused_in_expr(e, out),
                ast::Stmt::Let { init: None, .. } => {}
            }
        }
        if let Some(tail) = &block.expr {
            Self::find_unused_in_expr(tail, out);
        }
    }

    fn find_unused_in_expr(expr: &ast::Expr, out: &mut Vec<(String, Span)>) {
        match expr {
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => {
                Self::find_unused_in_expr(cond, out);
                Self::find_unused_in_block(then_block, out);
                if let Some(el) = else_expr {
                    Self::find_unused_in_expr(el, out);
                }
            }
            ast::Expr::While { cond, body } => {
                Self::find_unused_in_expr(cond, out);
                Self::find_unused_in_block(body, out);
            }
            ast::Expr::Each { iter, body, .. } => {
                Self::find_unused_in_expr(iter, out);
                Self::find_unused_in_block(body, out);
            }
            ast::Expr::Loop(body) | ast::Expr::Block(body) | ast::Expr::Zone { body, .. } => {
                Self::find_unused_in_block(body, out);
            }
            ast::Expr::Branch { target, arms } => {
                Self::find_unused_in_expr(target, out);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        Self::find_unused_in_expr(g, out);
                    }
                    Self::find_unused_in_expr(&arm.body, out);
                }
            }
            ast::Expr::Seek {
                body, catch_body, ..
            } => {
                Self::find_unused_in_block(body, out);
                if let Some(cb) = catch_body {
                    Self::find_unused_in_block(cb, out);
                }
            }
            ast::Expr::Call(callee, args) => {
                Self::find_unused_in_expr(callee, out);
                for arg in args {
                    Self::find_unused_in_expr(&arg.value, out);
                }
            }
            ast::Expr::Binary(_, lhs, rhs) => {
                Self::find_unused_in_expr(lhs, out);
                Self::find_unused_in_expr(rhs, out);
            }
            ast::Expr::Unary(_, inner)
            | ast::Expr::Return(inner)
            | ast::Expr::Raw(inner)
            | ast::Expr::Tide(inner)
            | ast::Expr::Cast(inner, _)
            | ast::Expr::Bind { body: inner, .. }
            | ast::Expr::Member(inner, _, _) => {
                Self::find_unused_in_expr(inner, out);
            }
            ast::Expr::Cascade { expr, context: ctx } => {
                Self::find_unused_in_expr(expr, out);
                if let Some(c) = ctx {
                    Self::find_unused_in_expr(c, out);
                }
            }
            ast::Expr::Index(base, idx) => {
                Self::find_unused_in_expr(base, out);
                Self::find_unused_in_expr(idx, out);
            }
            ast::Expr::StructLiteral { fields, .. } => {
                for (_, val) in fields {
                    Self::find_unused_in_expr(val, out);
                }
            }
            ast::Expr::Array(elems) => {
                for elem in elems {
                    Self::find_unused_in_expr(elem, out);
                }
            }
            ast::Expr::ArrayRepeat(val, count) => {
                Self::find_unused_in_expr(val, out);
                Self::find_unused_in_expr(count, out);
            }
            _ => {}
        }
    }
}

impl Lint<ast::Module> for UnusedVariableLint {
    fn name(&self) -> &str {
        "unused_variable"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if let Some(body) = &f.body {
                    let mut unused = Vec::new();
                    Self::find_unused_in_block(body, &mut unused);
                    for (name, span) in unused {
                        context.report(
                            izel_diagnostics::warning_with_code(
                                "W0009",
                                format!("unused local variable '{name}'"),
                            )
                            .with_labels(vec![
                                izel_diagnostics::primary_label(
                                    span,
                                    format!(
                                        "unused variable; prefix with '_{name}' if intentional"
                                    ),
                                ),
                            ]),
                        );
                    }
                }
            }
        });
    }
}

/// Reports duplicate or unused `draw` imports (`W0010`).
pub struct DeadImportLint;

impl DeadImportLint {
    fn collect_module_idents(module: &ast::Module) -> HashSet<String> {
        let mut idents = HashSet::new();
        visit_items(&module.items, &mut |item| match item {
            ast::Item::Forge(f) => {
                for gp in &f.generic_params {
                    for b in &gp.bounds {
                        idents.insert(b.clone());
                    }
                }
                for p in &f.params {
                    collect_type_idents(&p.ty, &mut idents);
                    if let Some(def) = &p.default_value {
                        collect_expr_idents(def, &mut idents);
                    }
                }
                collect_type_idents(&f.ret_type, &mut idents);
                for req in &f.requires {
                    collect_expr_idents(req, &mut idents);
                }
                for ens in &f.ensures {
                    collect_expr_idents(ens, &mut idents);
                }
                if let Some(body) = &f.body {
                    collect_block_idents(body, &mut idents);
                }
            }
            ast::Item::Shape(s) => {
                for gp in &s.generic_params {
                    for b in &gp.bounds {
                        idents.insert(b.clone());
                    }
                }
                for field in &s.fields {
                    collect_type_idents(&field.ty, &mut idents);
                }
                for inv in &s.invariants {
                    collect_expr_idents(inv, &mut idents);
                }
            }
            ast::Item::Scroll(sc) => {
                for v in &sc.variants {
                    if let Some(fields) = &v.fields {
                        for field in fields {
                            collect_type_idents(&field.ty, &mut idents);
                        }
                    }
                }
            }
            ast::Item::Impl(imp) => {
                collect_type_idents(&imp.target, &mut idents);
                if let Some(w) = &imp.weave {
                    collect_type_idents(w, &mut idents);
                }
            }
            ast::Item::Alias(a) => {
                collect_type_idents(&a.ty, &mut idents);
            }
            ast::Item::Weave(w) => {
                for parent in &w.parents {
                    collect_type_idents(parent, &mut idents);
                }
            }
            ast::Item::Dual(d) => {
                for gp in &d.generic_params {
                    for b in &gp.bounds {
                        idents.insert(b.clone());
                    }
                }
            }
            ast::Item::Static(s) => {
                collect_type_idents(&s.ty, &mut idents);
                if let Some(val) = &s.value {
                    collect_expr_idents(val, &mut idents);
                }
            }
            ast::Item::Echo(e) => {
                collect_block_idents(&e.body, &mut idents);
            }
            ast::Item::Macro(m) => {
                collect_block_idents(&m.body, &mut idents);
            }
            _ => {}
        });
        idents
    }

    fn find_dead_draws(module: &ast::Module) -> Vec<(String, Span, bool)> {
        let mut seen_paths = HashSet::new();
        let used_idents = Self::collect_module_idents(module);
        let mut dead = Vec::new();

        visit_items(&module.items, &mut |item| {
            if let ast::Item::Draw(draw) = item {
                let joined = draw.path.join("/");
                let key = if draw.is_wildcard {
                    format!("{joined}/*")
                } else {
                    joined.clone()
                };
                if !seen_paths.insert(key.clone()) {
                    dead.push((key, draw.span, true));
                    return;
                }
                // For non-std single-module imports (not wildcard), check if the module or any
                // prefixed identifier is referenced in the module body.
                let is_std = draw.path.first().map(|s| s.as_str()) == Some("std");
                if !is_std && !draw.is_wildcard {
                    if let Some(last) = draw.path.last() {
                        let prefix = format!("{last}_");
                        let referenced = used_idents.contains(last)
                            || used_idents.iter().any(|id| id.starts_with(&prefix));
                        if !referenced {
                            dead.push((joined, draw.span, false));
                        }
                    }
                }
            }
        });
        dead
    }
}

impl Lint<ast::Module> for DeadImportLint {
    fn name(&self) -> &str {
        "dead_import"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        for (path, span, is_dup) in Self::find_dead_draws(module) {
            let msg = if is_dup {
                format!("duplicate draw import '{path}'")
            } else {
                format!("unused draw import '{path}'")
            };
            context.report(
                izel_diagnostics::warning_with_code("W0010", msg).with_labels(vec![
                    izel_diagnostics::primary_label(span, "dead import can be removed"),
                ]),
            );
        }
    }
}

/// Reports `forge` functions that declare an effect in `!effect` clause not exercised in their body (`W0011`).
pub struct OverSpecifiedEffectLint;

impl OverSpecifiedEffectLint {
    fn call_matches_effect(call: &str, effect: &str) -> bool {
        match effect {
            "io" => {
                matches!(
                    call,
                    "print" | "println" | "eprint" | "eprintln" | "read_line" | "write" | "flush"
                ) || call.starts_with("io_")
                    || call.starts_with("fs_")
                    || call.starts_with("proc_")
            }
            "fs" => call.starts_with("fs_"),
            "net" => {
                call.starts_with("net_")
                    || call.starts_with("tcp_")
                    || call.starts_with("udp_")
                    || call.starts_with("http_")
            }
            "sync" => {
                call.starts_with("sync_")
                    || call.starts_with("atomic_")
                    || call.starts_with("mutex_")
                    || call.starts_with("chan_")
            }
            "thread" => call.starts_with("thread_"),
            "proc" | "process" => call.starts_with("proc_"),
            "alloc" => {
                matches!(
                    call,
                    "alloc"
                        | "malloc"
                        | "free"
                        | "realloc"
                        | "calloc"
                        | "read_line"
                        | "mem_alloc"
                        | "mem_calloc"
                        | "mem_realloc"
                        | "mem_free"
                ) || call.starts_with("box_")
                    || call.starts_with("vec_")
                    || call.starts_with("map_")
                    || (call.starts_with("str_") && !matches!(call, "str_len" | "str_byte_at"))
                    || call.starts_with("fs_")
                    || call.starts_with("net_")
                    || call.starts_with("tcp_")
                    || call.starts_with("udp_")
                    || call.starts_with("http_")
                    || call.starts_with("sync_")
                    || call.starts_with("atomic_")
                    || call.starts_with("mutex_")
                    || call.starts_with("chan_")
                    || call.starts_with("proc_")
            }
            "panic" => matches!(call, "panic" | "assert" | "unwrap" | "expect"),
            "unsafe" => false,
            _ => true,
        }
    }

    fn is_known_builtin_effect_call(call: &str) -> bool {
        matches!(
            call,
            "print"
                | "println"
                | "eprint"
                | "eprintln"
                | "read_line"
                | "write"
                | "flush"
                | "panic"
                | "assert"
                | "unwrap"
                | "expect"
                | "alloc"
                | "malloc"
                | "realloc"
                | "calloc"
                | "free"
        ) || call.starts_with("io_")
            || call.starts_with("mem_")
            || call.starts_with("vec_")
            || call.starts_with("map_")
            || call.starts_with("str_")
            || call.starts_with("box_")
            || call.starts_with("fs_")
            || call.starts_with("net_")
            || call.starts_with("tcp_")
            || call.starts_with("udp_")
            || call.starts_with("http_")
            || call.starts_with("sync_")
            || call.starts_with("atomic_")
            || call.starts_with("mutex_")
            || call.starts_with("chan_")
            || call.starts_with("thread_")
            || call.starts_with("proc_")
    }
}

impl Lint<ast::Module> for OverSpecifiedEffectLint {
    fn name(&self) -> &str {
        "over_specified_effect"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        let mut local_forge_effects: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        let mut qualified_forge_effects: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();

        fn collect_scoped(
            items: &[ast::Item],
            prefix: &mut Vec<String>,
            local: &mut std::collections::HashMap<String, Vec<String>>,
            qualified: &mut std::collections::HashMap<String, Vec<String>>,
        ) {
            for item in items {
                match item {
                    ast::Item::Forge(f) => {
                        if prefix.is_empty() {
                            local
                                .entry(f.name.clone())
                                .or_default()
                                .extend(f.effects.iter().cloned());
                        } else {
                            qualified
                                .entry(format!("{}::{}", prefix.join("::"), f.name))
                                .or_default()
                                .extend(f.effects.iter().cloned());
                        }
                    }
                    ast::Item::Ward(w) => {
                        prefix.push(w.name.clone());
                        collect_scoped(&w.items, prefix, local, qualified);
                        prefix.pop();
                    }
                    ast::Item::Dual(d) => {
                        prefix.push(d.name.clone());
                        collect_scoped(&d.items, prefix, local, qualified);
                        prefix.pop();
                    }
                    ast::Item::Impl(imp) => {
                        let target_name = match &imp.target {
                            ast::Type::Path(segs, _) if !segs.is_empty() => segs.join("::"),
                            ast::Type::Prim(name) => name.clone(),
                            other => format!("impl:{:?}", other),
                        };
                        prefix.push(target_name);
                        collect_scoped(&imp.items, prefix, local, qualified);
                        prefix.pop();
                    }
                    ast::Item::Weave(w) => {
                        prefix.push(w.name.clone());
                        for f in &w.methods {
                            qualified
                                .entry(format!("{}::{}", prefix.join("::"), f.name))
                                .or_default()
                                .extend(f.effects.iter().cloned());
                        }
                        prefix.pop();
                    }
                    ast::Item::Bridge(b) => {
                        collect_scoped(&b.items, prefix, local, qualified);
                    }
                    _ => {}
                }
            }
        }

        fn check_scoped(
            items: &[ast::Item],
            prefix: &mut Vec<String>,
            local: &std::collections::HashMap<String, Vec<String>>,
            qualified: &std::collections::HashMap<String, Vec<String>>,
            context: &mut LintContext,
        ) {
            for item in items {
                match item {
                    ast::Item::Forge(f) => {
                        check_forge(f, prefix, local, qualified, context);
                    }
                    ast::Item::Ward(w) => {
                        prefix.push(w.name.clone());
                        check_scoped(&w.items, prefix, local, qualified, context);
                        prefix.pop();
                    }
                    ast::Item::Dual(d) => {
                        prefix.push(d.name.clone());
                        check_scoped(&d.items, prefix, local, qualified, context);
                        prefix.pop();
                    }
                    ast::Item::Impl(imp) => {
                        let target_name = match &imp.target {
                            ast::Type::Path(segs, _) if !segs.is_empty() => segs.join("::"),
                            ast::Type::Prim(name) => name.clone(),
                            other => format!("impl:{:?}", other),
                        };
                        prefix.push(target_name);
                        check_scoped(&imp.items, prefix, local, qualified, context);
                        prefix.pop();
                    }
                    ast::Item::Weave(w) => {
                        prefix.push(w.name.clone());
                        for m in &w.methods {
                            check_forge(m, prefix, local, qualified, context);
                        }
                        prefix.pop();
                    }
                    ast::Item::Bridge(b) => {
                        check_scoped(&b.items, prefix, local, qualified, context);
                    }
                    _ => {}
                }
            }
        }

        fn resolve_unqualified<'a>(
            c: &str,
            prefix: &[String],
            local: &'a std::collections::HashMap<String, Vec<String>>,
            qualified: &'a std::collections::HashMap<String, Vec<String>>,
        ) -> Option<&'a Vec<String>> {
            for depth in (1..=prefix.len()).rev() {
                let scoped_key = format!("{}::{}", prefix[..depth].join("::"), c);
                if let Some(effs) = qualified.get(&scoped_key) {
                    return Some(effs);
                }
            }
            local.get(c)
        }

        fn resolve_qualified<'a>(
            c: &str,
            prefix: &[String],
            qualified: &'a std::collections::HashMap<String, Vec<String>>,
        ) -> Option<&'a Vec<String>> {
            for depth in (1..=prefix.len()).rev() {
                let scoped_key = format!("{}::{}", prefix[..depth].join("::"), c);
                if let Some(effs) = qualified.get(&scoped_key) {
                    return Some(effs);
                }
            }
            qualified.get(c)
        }

        fn check_forge(
            f: &ast::Forge,
            prefix: &[String],
            local: &std::collections::HashMap<String, Vec<String>>,
            qualified: &std::collections::HashMap<String, Vec<String>>,
            context: &mut LintContext,
        ) {
            if f.effects.is_empty() {
                return;
            }
            let Some(body) = &f.body else {
                return;
            };

            let mut calls = HashSet::new();
            let mut has_zone = false;
            let mut has_raw = false;
            collect_block_calls(body, &mut calls, &mut has_zone, &mut has_raw);

            // Calls to known builtins or module-local/scoped/qualified forges have known effects;
            // external/unresolved calls (including unknown qualified paths) remain opaque.
            let has_opaque_call = calls.iter().any(|c| {
                if c.contains("::") {
                    resolve_qualified(c.as_str(), prefix, qualified).is_none()
                } else {
                    resolve_unqualified(c.as_str(), prefix, local, qualified).is_none()
                        && !OverSpecifiedEffectLint::is_known_builtin_effect_call(c.as_str())
                }
            });

            for effect in &f.effects {
                let eff = effect.to_ascii_lowercase();
                if eff == "alloc" && has_zone {
                    continue;
                }
                if eff == "unsafe" && has_raw {
                    continue;
                }
                let matched_call = calls.iter().any(|c| {
                    if c == &f.name {
                        return false;
                    }
                    if c.contains("::") {
                        resolve_qualified(c.as_str(), prefix, qualified)
                            .is_some_and(|effs| effs.iter().any(|e| e.eq_ignore_ascii_case(&eff)))
                    } else if let Some(effs) =
                        resolve_unqualified(c.as_str(), prefix, local, qualified)
                    {
                        effs.iter().any(|e| e.eq_ignore_ascii_case(&eff))
                    } else {
                        OverSpecifiedEffectLint::call_matches_effect(c.as_str(), &eff)
                    }
                });
                if !matched_call && (calls.is_empty() || !has_opaque_call) {
                    context.report(
                        izel_diagnostics::warning_with_code(
                            "W0011",
                            format!(
                                "forge '{}' declares unused effect '{}' in `!effect` clause",
                                f.name, effect
                            ),
                        )
                        .with_labels(vec![
                            izel_diagnostics::primary_label(
                                f.name_span,
                                format!("effect '{effect}' is not exercised in body"),
                            ),
                        ]),
                    );
                }
            }
        }

        let mut prefix = Vec::new();
        collect_scoped(
            &module.items,
            &mut prefix,
            &mut local_forge_effects,
            &mut qualified_forge_effects,
        );
        check_scoped(
            &module.items,
            &mut prefix,
            &local_forge_effects,
            &qualified_forge_effects,
            context,
        );
    }
}

#[inline]
fn is_valid_span(source: &str, lo: usize, hi: usize) -> bool {
    lo < hi && hi <= source.len() && source.is_char_boundary(lo) && source.is_char_boundary(hi)
}

/// Collect machine-applicable single- and multi-edit [`Fixit`]s for a parsed module and source.
pub fn collect_fixits(module: &ast::Module, source: &str) -> Vec<Fixit> {
    let mut fixits = Vec::new();

    // Pre-lex identifier tokens once for accurate multi-edit renames (ignoring comments/strings).
    let mut ident_tokens: Vec<(String, Span)> = Vec::new();
    let mut lexer = Lexer::new(source, SourceId(0));
    loop {
        let tok = lexer.next_token();
        if tok.kind == TokenKind::Eof {
            break;
        }
        if tok.kind == TokenKind::Ident {
            let lo = tok.span.lo.0 as usize;
            let hi = tok.span.hi.0 as usize;
            ident_tokens.push((source.get(lo..hi).unwrap_or("").to_string(), tok.span));
        }
    }

    // 1. W0001: Multi-edit snake_case rename across declaration + all call sites
    let existing_idents: HashSet<&str> = ident_tokens.iter().map(|(s, _)| s.as_str()).collect();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut seen_targets: HashSet<String> = HashSet::new();
    visit_items(&module.items, &mut |item| {
        if let ast::Item::Forge(f) = item {
            if f.name.chars().any(|c| c.is_ascii_uppercase()) {
                if !seen_names.insert(f.name.clone()) {
                    return;
                }
                let target = to_snake_case(&f.name);
                if existing_idents.contains(target.as_str()) || !seen_targets.insert(target.clone())
                {
                    return;
                }
                let edits: Vec<TextEdit> = ident_tokens
                    .iter()
                    .filter(|(txt, _)| txt == &f.name)
                    .map(|(_, span)| TextEdit {
                        span: *span,
                        replacement: target.clone(),
                    })
                    .collect();
                if !edits.is_empty() {
                    fixits.push(Fixit::multi(
                        format!("Rename forge '{}' to '{}'", f.name, target),
                        "W0001",
                        edits,
                    ));
                }
            }
        }
    });

    // 2. W0009: Prefix unused local variable with `_`
    visit_items(&module.items, &mut |item| {
        if let ast::Item::Forge(f) = item {
            if let Some(body) = &f.body {
                let mut unused = Vec::new();
                UnusedVariableLint::find_unused_in_block(body, &mut unused);
                for (name, span) in unused {
                    let lo = span.lo.0 as usize;
                    let hi = span.hi.0 as usize;
                    if is_valid_span(source, lo, hi) {
                        fixits.push(Fixit::single(
                            format!("Prefix unused variable '{name}' with '_'"),
                            "W0009",
                            span,
                            format!("_{name}"),
                        ));
                    }
                }
            }
        }
    });

    // 3. W0010: Remove dead or duplicate `draw` import
    for (path, span, is_dup) in DeadImportLint::find_dead_draws(module) {
        let lo = span.lo.0 as usize;
        let mut hi = span.hi.0 as usize;
        if hi < source.len() && source.as_bytes()[hi] == b'\r' {
            hi += 1;
        }
        if hi < source.len() && source.as_bytes()[hi] == b'\n' {
            hi += 1;
        }
        if is_valid_span(source, lo, hi) {
            let title = if is_dup {
                format!("Remove duplicate import '{path}'")
            } else {
                format!("Remove unused import '{path}'")
            };
            fixits.push(Fixit::single(
                title,
                "W0010",
                Span::new(BytePos(lo as u32), BytePos(hi as u32), span.source_id),
                "",
            ));
        }
    }

    fixits
}

/// Builds the default AST lint manager.
pub fn default_lint_manager() -> LintManager<ast::Module> {
    let mut manager = LintManager::new();
    manager.add(SnakeCaseForgeLint);
    manager.add(EmptyForgeBodyLint);
    manager.add(PascalCaseTypeLint);
    manager.add(DuplicateParamLint);
    manager.add(EmptyZoneLint);
    manager.add(SelfAssignLint);
    manager.add(UnreachableAfterGiveLint);
    manager.add(BooleanComparisonLint);
    manager.add(UnusedVariableLint);
    manager.add(DeadImportLint);
    manager.add(OverSpecifiedEffectLint);
    manager
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0291_tests {
    use super::*;

    #[test]
    fn test_v0291_lint_all_ast_forms_effects_and_fixits() {
        let src = r#"
draw std/io
draw std/net

shape bad_shape<T> {
    val: T,
    arr: [i32; 4],
    tup: (i32, bool),
}

enum BadEnum {
    Some(i32),
    None,
}

forge BadName(x: i32, x: i32) -> i32 ! IO, Net {
    let ~a = x
    a = a
    let unused_val = 42
    let b = (a == true)
    let c = (false != b)
    zone empty_z {}
    given c {
        let arr = [1, 2, 3]
        let t = (1, 2)
        println_int(arr[0])
    } else {
        println_int(0)
    }
    cycle i in 0..3 {
        let _ = i
    }
    seek a {
        0 => println_int(0),
        _ => println_int(1),
    }
    give a
    let dead = 99
}

forge EmptyForge() {}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let module = lowerer.lower_module(&cst);

        let mut mgr = default_lint_manager();
        mgr.add(NoOpLint);
        let diags = mgr.run(&module);
        assert!(!diags.is_empty());

        let fixits = collect_fixits(&module, src);
        assert!(!fixits.is_empty());

        // Exercise LintContext::default and LintManager::default and to_snake_case
        let _ = LintContext::default();
        let _ = LintManager::<ast::Module>::default();
        assert_eq!(to_snake_case("MyServer"), "my_server");
        assert_eq!(to_snake_case("already_snake"), "already_snake");
    }

    #[test]
    fn test_v0292_lint_exhaustive_ast_walkers_and_rules() {
        use izel_parser::ast::{
            Arg, Arm, BinaryOp, Block, Expr, Forge, GenericArg, Impl, Item, Literal, Module, Param,
            Pattern, Stmt, Type, UnaryOp, Visibility, Weave,
        };
        use izel_span::Span;
        use std::collections::HashSet;

        let sp = Span::dummy();
        let id = |name: &str| Expr::Ident(name.to_string(), sp);
        let blk = |stmts: Vec<Stmt>| Block {
            stmts,
            expr: None,
            span: sp,
        };

        // 1. All ast::Type & GenericArg variants
        let mut out = HashSet::new();
        let ty_path = Type::Path(
            vec!["Mod".into(), "Thing".into()],
            vec![
                GenericArg::Type(Type::Prim("int".into())),
                GenericArg::Expr(id("N")),
            ],
        );
        let ty_all = vec![
            ty_path.clone(),
            Type::Optional(Box::new(Type::Prim("u8".into()))),
            Type::Cascade(Box::new(Type::Prim("u16".into()))),
            Type::Pointer(Box::new(Type::Prim("u32".into())), false),
            Type::Slice(Box::new(Type::Prim("u64".into()))),
            Type::Witness(Box::new(GenericArg::Type(Type::Prim("Proof".into())))),
            Type::Function {
                params: vec![Type::Prim("A".into())],
                ret: Box::new(Type::Prim("B".into())),
                effects: vec![],
            },
            Type::SelfType,
            Type::Error,
        ];
        for t in &ty_all {
            collect_type_idents(t, &mut out);
        }
        assert!(
            out.contains("Mod") && out.contains("N") && out.contains("Proof") && out.contains("B")
        );

        // 2. All ast::Pattern variants
        let pat_all = Pattern::Or(vec![
            Pattern::Variant("Enum::Var".into(), vec![Pattern::Wildcard]),
            Pattern::Struct {
                path: ty_path.clone(),
                fields: vec![("f".into(), Pattern::Ident("x".into(), false, sp))],
            },
            Pattern::Tuple(vec![
                Pattern::Literal(Literal::Int(1)),
                Pattern::Rest("rest".into()),
            ]),
            Pattern::Slice(vec![Pattern::Wildcard]),
        ]);
        collect_pattern_idents(&pat_all, &mut out);
        assert!(out.contains("Enum") && out.contains("Var"));

        // 3. All ast::Expr variants (hits collect_expr_idents & collect_block_calls!)
        let call_expr = |name: &str| {
            Expr::Call(
                Box::new(id(name)),
                vec![Arg {
                    label: None,
                    value: id("arg_val"),
                    span: sp,
                }],
            )
        };
        let member_call = Expr::Call(
            Box::new(Expr::Member(Box::new(id("obj")), "method_call".into(), sp)),
            vec![],
        );
        let path_call = Expr::Call(
            Box::new(Expr::Path(
                vec!["fs".into(), "read_file".into()],
                vec![GenericArg::Type(Type::Prim("T".into()))],
            )),
            vec![],
        );
        let exprs = vec![
            Expr::Path(
                vec!["P".into(), "Q".into()],
                vec![GenericArg::Expr(id("K"))],
            ),
            Expr::Binary(
                BinaryOp::Add,
                Box::new(call_expr("lhs_fn")),
                Box::new(call_expr("rhs_fn")),
            ),
            Expr::Unary(UnaryOp::Neg, Box::new(call_expr("un_fn"))),
            Expr::Return(Box::new(call_expr("ret_fn"))),
            Expr::Raw(Box::new(call_expr("raw_fn"))),
            Expr::Tide(Box::new(call_expr("tide_fn"))),
            member_call,
            path_call,
            Expr::Index(Box::new(call_expr("arr_fn")), Box::new(call_expr("idx_fn"))),
            Expr::Given {
                cond: Box::new(call_expr("cond_fn")),
                then_block: blk(vec![Stmt::Expr(call_expr("then_fn"))]),
                else_expr: Some(Box::new(call_expr("else_fn"))),
            },
            Expr::While {
                cond: Box::new(call_expr("wcond_fn")),
                body: blk(vec![Stmt::Expr(call_expr("wbody_fn"))]),
            },
            Expr::Each {
                var: "i".into(),
                iter: Box::new(call_expr("iter_fn")),
                body: blk(vec![Stmt::Expr(call_expr("ebody_fn"))]),
            },
            Expr::Loop(blk(vec![Stmt::Expr(call_expr("loop_fn"))])),
            Expr::Block(blk(vec![Stmt::Expr(call_expr("blk_fn"))])),
            Expr::Zone {
                name: "z".into(),
                body: blk(vec![Stmt::Expr(call_expr("zone_fn"))]),
            },
            Expr::Branch {
                target: Box::new(call_expr("br_tgt")),
                arms: vec![Arm {
                    pattern: pat_all.clone(),
                    guard: Some(call_expr("guard_fn")),
                    body: call_expr("arm_fn"),
                    span: sp,
                }],
            },
            Expr::StructLiteral {
                path: ty_path.clone(),
                fields: vec![("f".into(), call_expr("field_fn"))],
            },
            Expr::Bind {
                params: vec![],
                body: Box::new(call_expr("bind_fn")),
            },
            Expr::Cascade {
                expr: Box::new(call_expr("casc_fn")),
                context: Some(Box::new(call_expr("ctx_fn"))),
            },
            Expr::Seek {
                body: blk(vec![Stmt::Expr(call_expr("seek_fn"))]),
                catch_var: Some("e".into()),
                catch_body: Some(blk(vec![Stmt::Expr(call_expr("catch_fn"))])),
            },
            Expr::WitnessNew(Box::new(GenericArg::Type(Type::Prim("W".into())))),
            Expr::Literal(Literal::Bool(true)),
            Expr::Next,
            Expr::Break,
        ];
        let mut big_block = blk(exprs.into_iter().map(Stmt::Expr).collect());
        big_block.expr = Some(Box::new(call_expr("tail_fn")));
        collect_block_idents(&big_block, &mut out);
        let mut calls = HashSet::new();
        let mut has_zone = false;
        let mut has_raw = false;
        collect_block_calls(&big_block, &mut calls, &mut has_zone, &mut has_raw);
        assert!(has_zone && has_raw);
        assert!(!calls.is_empty());
        assert!(calls.contains("catch_fn"));
        assert!(calls.contains("guard_fn"));
        assert!(calls.contains("tail_fn"));

        // 4. visit_items over Impl + Weave
        let dummy_forge = Forge {
            name: "BadMethod".into(),
            name_span: sp,
            visibility: Visibility::Open,
            is_flow: false,
            generic_params: vec![],
            params: vec![Param {
                name: "a".into(),
                ty: Type::Prim("int".into()),
                default_value: None,
                is_variadic: false,
                span: sp,
            }],
            ret_type: Type::Prim("void".into()),
            effects: vec![],
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: Some(blk(vec![])),
            span: sp,
        };
        let module = Module {
            items: vec![
                Item::Impl(Impl {
                    target: Type::Prim("MyType".into()),
                    weave: None,
                    items: vec![Item::Forge(dummy_forge.clone())],
                    attributes: vec![],
                    span: sp,
                }),
                Item::Weave(Weave {
                    name: "badWeave".into(),
                    visibility: Visibility::Open,
                    parents: vec![],
                    associated_types: vec![],
                    methods: vec![dummy_forge],
                    attributes: vec![],
                    span: sp,
                }),
            ],
        };
        let diags = default_lint_manager().run(&module);
        assert!(!diags.is_empty());
        let _ = <NoOpLint as Lint<Module>>::name(&NoOpLint);
        NoOpLint.check(&module, &mut LintContext::default());
        let _ = LintManager::<Module>::default().run(&module);
    }

    #[test]
    fn test_v0292_lint_effect_matchers_and_all_names() {
        // Exercise every branch of call_matches_effect & is_known_builtin_effect_call
        let cases = [
            ("print", "io", true),
            ("io_read", "io", true),
            ("fs_read", "io", true),
            ("proc_run", "io", true),
            ("proc_spawn", "io", true),
            ("fs_open", "fs", true),
            ("net_get", "net", true),
            ("tcp_connect", "net", true),
            ("udp_bind", "net", true),
            ("http_get", "net", true),
            ("sync_lock", "sync", true),
            ("atomic_load", "sync", true),
            ("mutex_new", "sync", true),
            ("chan_send", "sync", true),
            ("thread_spawn", "thread", true),
            ("proc_exec", "proc", true),
            ("proc_exec", "process", true),
            ("alloc", "alloc", true),
            ("mem_alloc", "alloc", true),
            ("malloc", "alloc", true),
            ("vec_new", "alloc", true),
            ("map_new", "alloc", true),
            ("str_cat", "alloc", true),
            ("fs_read", "alloc", true),
            ("net_get", "alloc", true),
            ("tcp_read", "alloc", true),
            ("udp_recv", "alloc", true),
            ("http_post", "alloc", true),
            ("sync_wait", "alloc", true),
            ("atomic_add", "alloc", true),
            ("mutex_lock", "alloc", true),
            ("chan_recv", "alloc", true),
            ("proc_spawn", "alloc", true),
            ("read_line", "alloc", true),
            ("panic", "panic", true),
            ("assert", "panic", true),
            ("unwrap", "panic", true),
            ("expect", "panic", true),
            ("anything", "unsafe", false),
            ("anything", "custom_effect", true),
        ];
        for (call, eff, expected) in cases {
            assert_eq!(
                OverSpecifiedEffectLint::call_matches_effect(call, eff),
                expected,
                "{call}/{eff}"
            );
            let _ = OverSpecifiedEffectLint::is_known_builtin_effect_call(call);
        }
        assert!(!OverSpecifiedEffectLint::is_known_builtin_effect_call(
            "pure_helper"
        ));

        // Exercise .name() on every built-in lint
        assert_eq!(SnakeCaseForgeLint.name(), "snake_case_forge");
        assert_eq!(EmptyForgeBodyLint.name(), "empty_forge_body");
        assert_eq!(PascalCaseTypeLint.name(), "pascal_case_type");
        assert_eq!(DuplicateParamLint.name(), "duplicate_param");
        assert_eq!(EmptyZoneLint.name(), "empty_zone");
        assert_eq!(SelfAssignLint.name(), "self_assign");
        assert_eq!(UnreachableAfterGiveLint.name(), "unreachable_after_give");
        assert_eq!(BooleanComparisonLint.name(), "boolean_comparison");
        assert_eq!(UnusedVariableLint.name(), "unused_variable");
        assert_eq!(DeadImportLint.name(), "dead_import");
        assert_eq!(OverSpecifiedEffectLint.name(), "over_specified_effect");
    }

    #[test]
    fn test_v0292_lint_item_idents_and_stmt_visitors() {
        let src = r#"
draw std::io;
draw std::math::UNUSED_THING;

weave Base {}
weave Child: Base {}

shape Boxed<T: Base> {
    val: T,
    invariant val > 0,
}

scroll Choice {
    Empty,
    Payload { item: i32 },
}

dual Pair<T: Base> {
    encode(x: T) -> i32 { give 1 }
    decode(y: i32) -> i32 { give y }
}

static GLOBAL_N: i32 = 42;

macro my_mac() {
    let m = 1;
    give m
}

forge helper<T: Base>(a: T = GLOBAL_N) -> i32
    requires a > 0
    ensures result >= 0
{
    let uninit;
    let obj = Boxed { val: a };
    uninit = obj.val;
    give uninit
}

forge main() {
    let x = 1;
    x
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let module = lowerer.lower_module(&cst);
        let mgr = default_lint_manager();
        let _ = mgr.run(&module);
        let _ = collect_fixits(&module, src);
    }

    #[test]
    fn test_v0292_lint_effects_dead_imports_crlf_and_stmt_walkers() {
        let src = concat!(
            "draw std::io::UnusedCrlf;\r\n",
            "draw pkg::UsedReq;\r\n",
            "draw pkg::UsedEns;\r\n",
            "draw pkg::UsedInv;\r\n",
            "draw pkg::UsedField;\r\n",
            "draw pkg::UsedWeave;\r\n",
            "draw pkg::UsedAlias;\r\n",
            "draw pkg::UsedParent;\r\n",
            "draw pkg::UsedConst;\r\n",
            "draw pkg::UsedEcho;\r\n",
            "alias MyAlias = UsedAlias;\r\n",
            "const MY_C: i32 = UsedConst;\r\n",
            "weave ChildW: UsedParent { forge ping(self) -> i32; }\r\n",
            "shape InvShape { x: i32, invariant UsedInv > 0 }\r\n",
            "scroll StructScr { S { f: UsedField } }\r\n",
            "impl UsedWeave for InvShape { forge ping(self) -> i32 { give 1 } }\r\n",
            "echo MyEcho { let e = UsedEcho; give e }\r\n",
            "forge eff_alloc(obj: InvShape, arr: [i32]) -> i32\r\n",
            "    effects(alloc)\r\n",
            "    requires UsedReq > 0\r\n",
            "    ensures UsedEns > 0\r\n",
            "{\r\n",
            "    let uninit;\r\n",
            "    let a = obj.x;\r\n",
            "    let b = a;\r\n",
            "    uninit = b;\r\n",
            "    let _c = (arr[0])(1);\r\n",
            "    zone z { let _u = uninit; give _u }\r\n",
            "}\r\n",
            "forge eff_unsafe() -> i32 effects(unsafe) {\r\n",
            "    raw { give 1 }\r\n",
            "}\r\n",
        );
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let module = lowerer.lower_module(&cst);
        let mgr = default_lint_manager();
        let _ = mgr.run(&module);
        let fixits = collect_fixits(&module, src);
        assert!(!fixits.is_empty());
    }

    #[test]
    fn test_v0292_lint_effects_zone_raw_contracts_and_scroll_weave_idents() {
        let src = r#"
            draw std/math;
            weave Base {}
            weave Child: Base {}
            shape Boxed {
                v: i64,
                invariant v >= 0
            }
            scroll Kind {
                Pair { a: i64, b: i64 },
                Empty
            }
            forge ok_alloc() -> i64 ~ [alloc]
                requires true
                ensures true
            {
                let x: i64;
                let ~y = 1;
                y = 2;
                let b = Boxed { v: 1 };
                let _ = b.v;
                let _ = (bind || 1)();
                zone scratch { give 1 }
            }
            forge ok_unsafe() -> i64 ~ [unsafe] {
                raw { give 1 }
            }
        "#;
        let tokens = {
            let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut v = Vec::new();
            loop {
                let t = lex.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                v.push(t);
                if eof {
                    break;
                }
            }
            v
        };
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mgr = default_lint_manager();
        let _ = mgr.run(&ast);
    }

    #[test]
    fn test_v0292_lint_unused_effects_imports_and_assign_branches() {
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(1),
            izel_span::SourceId(0),
        );
        let ident_expr = |s: &str| ast::Expr::Ident(s.to_string(), sp);
        let path_ty = |s: &str| ast::Type::Path(vec![s.to_string()], vec![]);

        let module = ast::Module {
            items: vec![
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string(), "used_req".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string(), "used_ens".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string(), "used_inv".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string(), "used_scroll".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string(), "used_alias".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string(), "used_parent".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
                ast::Item::Forge(ast::Forge {
                    name: "f_alloc_zone".to_string(),
                    name_span: sp,
                    visibility: ast::Visibility::Hidden,
                    is_flow: false,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: path_ty("i32"),
                    effects: vec!["alloc".to_string()],
                    attributes: vec![],
                    requires: vec![ident_expr("used_req")],
                    ensures: vec![ident_expr("used_ens")],
                    body: Some(ast::Block {
                        stmts: vec![
                            ast::Stmt::Let {
                                pat: ast::Pattern::Ident("uninit_var".to_string(), false, sp),
                                ty: Some(path_ty("i32")),
                                init: None,
                                span: sp,
                            },
                            ast::Stmt::Let {
                                pat: ast::Pattern::Ident("a".to_string(), true, sp),
                                ty: None,
                                init: Some(ast::Expr::Literal(ast::Literal::Int(1))),
                                span: sp,
                            },
                            ast::Stmt::Let {
                                pat: ast::Pattern::Ident("b".to_string(), false, sp),
                                ty: None,
                                init: Some(ident_expr("a")),
                                span: sp,
                            },
                            ast::Stmt::Assign {
                                target: ident_expr("a"),
                                expr: ast::Expr::Member(
                                    Box::new(ident_expr("b")),
                                    "field".to_string(),
                                    sp,
                                ),
                                span: sp,
                            },
                            ast::Stmt::Expr(ast::Expr::Call(
                                Box::new(ast::Expr::Call(Box::new(ident_expr("get_fn")), vec![])),
                                vec![],
                            )),
                        ],
                        expr: Some(Box::new(ast::Expr::Zone {
                            name: "z".to_string(),
                            body: ast::Block {
                                stmts: vec![],
                                expr: Some(Box::new(ident_expr("a"))),
                                span: sp,
                            },
                        })),
                        span: sp,
                    }),
                    span: sp,
                }),
                ast::Item::Forge(ast::Forge {
                    name: "f_unsafe_raw".to_string(),
                    name_span: sp,
                    visibility: ast::Visibility::Hidden,
                    is_flow: false,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: path_ty("i32"),
                    effects: vec!["unsafe".to_string()],
                    attributes: vec![],
                    requires: vec![],
                    ensures: vec![],
                    body: Some(ast::Block {
                        stmts: vec![],
                        expr: Some(Box::new(ast::Expr::Raw(Box::new(ast::Expr::Literal(
                            ast::Literal::Int(1),
                        ))))),
                        span: sp,
                    }),
                    span: sp,
                }),
                ast::Item::Shape(ast::Shape {
                    name: "S".to_string(),
                    visibility: ast::Visibility::Hidden,
                    generic_params: vec![],
                    fields: vec![],
                    attributes: vec![],
                    invariants: vec![ident_expr("used_inv")],
                    span: sp,
                }),
                ast::Item::Scroll(ast::Scroll {
                    name: "Sc".to_string(),
                    visibility: ast::Visibility::Hidden,
                    variants: vec![ast::Variant {
                        name: "V".to_string(),
                        fields: Some(vec![ast::Field {
                            name: "x".to_string(),
                            visibility: ast::Visibility::Hidden,
                            ty: path_ty("used_scroll"),
                            span: sp,
                        }]),
                        span: sp,
                    }],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Alias(ast::Alias {
                    name: "Al".to_string(),
                    visibility: ast::Visibility::Hidden,
                    ty: path_ty("used_alias"),
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Weave(ast::Weave {
                    name: "Wv".to_string(),
                    visibility: ast::Visibility::Hidden,
                    parents: vec![path_ty("used_parent")],
                    associated_types: vec![],
                    methods: vec![],
                    attributes: vec![],
                    span: sp,
                }),
            ],
        };
        let mgr = default_lint_manager();
        let diags = mgr.run(&module);
        assert!(
            !diags.iter().any(|d| d.code.as_deref() == Some("W0002")),
            "expected all imports used, got: {:?}",
            diags
        );
        assert!(
            !diags.iter().any(|d| d.code.as_deref() == Some("W0011")),
            "expected effects used via zone/raw, got: {:?}",
            diags
        );
    }

    #[test]
    fn test_v0301_lint_none_branches_and_clean_fixits() {
        let src = r#"
            forge clean_fn(flag: bool, x: i64) -> i64 {
                let uninit: i64;
                when flag {
                    let y = 1;
                    let _ = y;
                }
                sift x {
                    1 => 10,
                    _ => 20
                }
                seek {
                    let z = 3;
                    let _ = z;
                }
                let used_var = 1;
                give used_var;
            }
        "#;
        let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let ast_mod = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mgr = default_lint_manager();
        let _ = mgr.run(&ast_mod);
        let clean_src = "forge clean_fn() { let used_var = 1; give used_var; }\n";
        let mut lex2 = izel_lexer::Lexer::new(clean_src, izel_span::SourceId(0));
        let mut toks2 = Vec::new();
        loop {
            let t = lex2.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks2.push(t);
            if eof {
                break;
            }
        }
        let cst2 = izel_parser::Parser::new(toks2, clean_src.to_string()).parse_source_file();
        let ast_mod2 = izel_ast_lower::Lowerer::new(clean_src).lower_module(&cst2);
        let fixits = collect_fixits(&ast_mod2, clean_src);
        assert!(fixits.is_empty());
    }

    #[test]
    fn lint_and_fixit_edge_branches_all_covered() {
        // is_valid_span false branches: lo >= hi, hi > len, non-char-boundary lo & hi
        assert!(!is_valid_span("abc", 2, 2));
        assert!(!is_valid_span("abc", 0, 10));
        assert!(!is_valid_span("é", 1, 2));
        assert!(!is_valid_span("é", 0, 1));
        assert!(is_valid_span("abc", 0, 3));

        // collect_pattern_idents with empty segment (::Foo)
        let mut pat_idents = HashSet::new();
        collect_pattern_idents(
            &ast::Pattern::Variant("::Foo".into(), vec![]),
            &mut pat_idents,
        );
        assert!(pat_idents.contains("Foo"));

        // Comprehensive source hitting Given without else, Branch arm without guard,
        // Cascade without context, Seek without catch, Assign lhs != rhs, Binary Eq without bool,
        // Static without value, wildcard draw, opaque call in !effect, CRLF & EOF dead draw,
        // and colliding snake_case rename targets (FooBar + fooBar).
        let src = concat!(
            "draw mymod/*
",
            "draw unused_crlf
",
            "forge opaque_helper() -> i64 { give 1; }
",
            "forge FooBar() -> i64 { give 1; }
",
            "forge fooBar() -> i64 { give 2; }
",
            "forge effect_opaque() -> i64 !io {
",
            "    let a = opaque_helper();
",
            "    let mut x = 1;
",
            "    let y = 2;
",
            "    x = y;
",
            "    given x == y { let z = x; }
",
            "    branch x { 1 => 2, _ => 3 }
",
            "    seek { x; }
",
            "    give a;
",
            "}
",
            "draw unused_eof"
        );
        let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let mut ast_mod = izel_ast_lower::Lowerer::new(src).lower_module(&cst);

        // Add synthetic items to cover Static without value, Cascade without context,
        // Call with empty path, and a PascalCase forge absent from `source` (edits.is_empty()).
        let sp = Span::dummy();
        ast_mod.items.push(ast::Item::Static(ast::Static {
            name: "UNINIT_S".into(),
            visibility: ast::Visibility::Hidden,
            ty: ast::Type::Prim("i64".into()),
            value: None,
            is_mut: false,
            attributes: vec![],
            span: sp,
        }));
        ast_mod.items.push(ast::Item::Forge(ast::Forge {
            name: "GhostCamel".into(),
            name_span: sp,
            visibility: ast::Visibility::Hidden,
            is_flow: false,
            generic_params: vec![],
            params: vec![],
            ret_type: ast::Type::Prim("void".into()),
            effects: vec![],
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: Some(ast::Block {
                stmts: vec![
                    ast::Stmt::Expr(ast::Expr::Cascade {
                        expr: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                        context: None,
                    }),
                    ast::Stmt::Expr(ast::Expr::Call(
                        Box::new(ast::Expr::Path(vec![], vec![])),
                        vec![],
                    )),
                ],
                expr: None,
                span: sp,
            }),
            span: sp,
        }));

        let mgr = default_lint_manager();
        let _ = mgr.run(&ast_mod);
        let fixits = collect_fixits(&ast_mod, src);
        assert!(!fixits.is_empty());
    }

    #[test]
    fn test_v0302_lint_unit_100_percent_coverage() {
        let src = r#"
draw foo::bar;
draw foo::bar;

ward Inner {
    forge unused_eff() -> i64 !effect(io) {
        let mut x = 1;
        x = x;
        zone empty {}
        given true {
            let a = 1;
        } else {
            let unused_else = 2;
        }
        given false {
            let b = 3;
        }
        while false {
            let c = 4;
        }
        give 0;
        let dead_after_give = 5;
    }
}
"#;
        let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let ast_mod = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mgr = default_lint_manager();
        let diags = mgr.run(&ast_mod);
        assert!(!diags.is_empty());
        let fixits = collect_fixits(&ast_mod, src);
        assert!(!fixits.is_empty());

        // Exercise invalid-span false branches in collect_fixits (L1183, L1232, L1255)
        let bad_fixits = collect_fixits(&ast_mod, "");
        assert!(bad_fixits.is_empty());

        // Wave 5C: cover all remaining lint branches (W0005, W0006, W0007, W0008, W0011, dup names/targets, while/else, _unused)
        let src_w5 = r#"
forge BadName(_ignored: i64) -> i64 !io {
    let ~x: i64 = 1;
    let _unused_prefixed: i64 = 2;
    x = x;
    zone empty_z {}
    given x == true {
        x = 2;
    } else {
        given true == x {
            x = 3;
        }
    }
    while x < 5 {
        x = x + 1;
    }
    give x;
    let dead: i64 = 9;
}
forge BadName() -> i64 { 0 }
forge collision_fn() -> i64 { 0 }
forge CollisionFn() -> i64 { 0 }
forge alloc_no_zone() -> i64 !alloc { 1 }
forge unsafe_no_raw() -> i64 !unsafe { 1 }
"#;
        let mut l5 = izel_lexer::Lexer::new(src_w5, izel_span::SourceId(0));
        let mut t5 = Vec::new();
        loop {
            let t = l5.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            t5.push(t);
            if eof {
                break;
            }
        }
        let cst5 = izel_parser::Parser::new(t5, src_w5.to_string()).parse_source_file();
        let mod5 = izel_ast_lower::Lowerer::new(src_w5).lower_module(&cst5);
        let diags5 = mgr.run(&mod5);
        assert!(!diags5.is_empty());
        let _ = collect_fixits(&mod5, src_w5);
        let _ = collect_fixits(&mod5, "");

        // Also cover empty Draw path (L987) and non-duplicate param / underscore param (L551)
        let mod_empty_draw = ast::Module {
            items: vec![ast::Item::Draw(ast::Draw {
                path: vec![],
                is_wildcard: false,
                span: Span::new(
                    izel_span::BytePos(0),
                    izel_span::BytePos(0),
                    izel_span::SourceId(0),
                ),
            })],
        };
        let _ = mgr.run(&mod_empty_draw);
    }

    #[test]
    fn wave7_lint_empty_path_and_cascade_without_context() {
        use izel_span::{BytePos, SourceId, Span};

        let span = Span::new(BytePos(0), BytePos(1), SourceId(0));
        let empty_path_call = ast::Expr::Call(Box::new(ast::Expr::Path(vec![], vec![])), vec![]);
        let cascade_no_ctx = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Ident("x".to_string(), span)),
            context: None,
        };
        let block = ast::Block {
            stmts: vec![
                ast::Stmt::Expr(empty_path_call),
                ast::Stmt::Expr(cascade_no_ctx),
            ],
            expr: None,
            span,
        };
        let mut calls = std::collections::HashSet::new();
        let mut has_zone = false;
        let mut has_raw = false;
        collect_block_calls(&block, &mut calls, &mut has_zone, &mut has_raw);
        assert!(calls.is_empty());
        assert!(!has_zone && !has_raw);
    }

    #[test]
    fn wave8_lint_remaining_three_branches() {
        // L585 F: stmts empty but expr is Some
        // L1141 F: matched_call == true (~[io] calling println)
        // L1141 T: !matched_call && !calls.is_empty() && has_opaque_call (~[io] calling opaque_ext)
        let src = r#"
forge tail_only() -> i64 { zone z { 42 } }
forge matched_io() !io { println("hi") }
forge opaque_io() !io { unknown_opaque_fn() }
forge mismatch_io() !io { net_connect() }
forge empty_io() !io { let x = 1; }
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut mgr = LintManager::new();
        mgr.add(EmptyForgeBodyLint);
        mgr.add(EmptyZoneLint);
        mgr.add(OverSpecifiedEffectLint);
        let _ = mgr.run(&module);
    }

    #[test]
    fn wave10_non_empty_zone_stmts_in_unit_test() {
        let src = "forge f() { zone z { let x = 1; } }";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut mgr = LintManager::new();
        mgr.add(EmptyZoneLint);
        let diags = mgr.run(&module);
        assert!(diags.is_empty());
    }

    #[test]
    fn test_v0590_empty_zone_and_self_assign_nested_recursion() {
        let src = r#"
forge main() {
    let ~x = 1
    let a = zone z1 {}
    x = zone z2 {}
    given true {
        x = x
        zone z3 {}
    } else {
        while false {
            x = x
        }
    }
    each i in items {
        zone z4 {}
    }
    loop {
        x = x
    }
    {
        zone z5 {}
    }
    branch x {
        _ => zone z6 {}
    }
    forge inner() {}
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        EmptyZoneLint.check(&ast, &mut ctx);
        SelfAssignLint.check(&ast, &mut ctx);
        let w5 = ctx
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("W0005"))
            .count();
        let w6 = ctx
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("W0006"))
            .count();
        assert!(w5 == 6, "expected nested empty zones, got {w5}");
        assert!(w6 == 3, "expected nested self assigns, got {w6}");
    }

    #[test]
    fn test_v0600_walk_expr_children_full_coverage() {
        let empty_zone = |name: &str| ast::Expr::Zone {
            name: name.to_string(),
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            },
        };
        let mut exprs = vec![
            ast::Expr::Binary(
                ast::BinaryOp::Add,
                Box::new(empty_zone("b1")),
                Box::new(empty_zone("b2")),
            ),
            ast::Expr::Index(Box::new(empty_zone("i1")), Box::new(empty_zone("i2"))),
            ast::Expr::Unary(ast::UnaryOp::Neg, Box::new(empty_zone("u1"))),
            ast::Expr::Member(Box::new(empty_zone("m1")), "f".to_string(), Span::dummy()),
            ast::Expr::Raw(Box::new(empty_zone("r1"))),
            ast::Expr::Return(Box::new(empty_zone("ret1"))),
            ast::Expr::Tide(Box::new(empty_zone("t1"))),
            ast::Expr::Cast(
                Box::new(empty_zone("c1")),
                ast::Type::Prim("i64".to_string()),
            ),
            ast::Expr::Call(
                Box::new(empty_zone("cal")),
                vec![ast::Arg {
                    label: None,
                    value: empty_zone("arg1"),
                    span: Span::dummy(),
                }],
            ),
            ast::Expr::Bind {
                params: vec!["x".to_string()],
                body: Box::new(empty_zone("bind1")),
            },
            ast::Expr::StructLiteral {
                path: ast::Type::Prim("S".to_string()),
                fields: vec![("f".to_string(), empty_zone("sf1"))],
            },
            ast::Expr::Cascade {
                expr: Box::new(empty_zone("cas1")),
                context: Some(Box::new(empty_zone("cas2"))),
            },
            ast::Expr::Cascade {
                expr: Box::new(empty_zone("cas3")),
                context: None,
            },
            ast::Expr::Seek {
                body: ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(empty_zone("sk1"))),
                    span: Span::dummy(),
                },
                catch_var: Some("e".to_string()),
                catch_body: Some(ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(empty_zone("sk2"))),
                    span: Span::dummy(),
                }),
            },
            ast::Expr::Seek {
                body: ast::Block {
                    stmts: vec![],
                    expr: None,
                    span: Span::dummy(),
                },
                catch_var: None,
                catch_body: None,
            },
            ast::Expr::Literal(ast::Literal::Int(1)),
            ast::Expr::Ident("x".to_string(), Span::dummy()),
            ast::Expr::Path(vec!["a".to_string()], vec![]),
            ast::Expr::Next,
            ast::Expr::Break,
            ast::Expr::WitnessNew(Box::new(ast::GenericArg::Type(ast::Type::Prim(
                "i64".to_string(),
            )))),
        ];
        let block = ast::Block {
            stmts: exprs.drain(..).map(ast::Stmt::Expr).collect(),
            expr: None,
            span: Span::dummy(),
        };
        let mut ctx = LintContext::new();
        super::EmptyZoneLint::check_block(&block, &mut ctx);
        assert_eq!(ctx.diagnostics.len(), 19);

        // Also cover Expr::Cast in all default lint walkers.
        let src = "forge f(x: i32) -> i64 { give x as i64 }";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let _ = default_lint_manager().run(&module);
    }

    #[test]
    fn test_v0610_walk_expr_children_visits_branch_arm_guard() {
        let empty_zone = ast::Expr::Zone {
            name: "z_guard".to_string(),
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            },
        };
        let branch = ast::Expr::Branch {
            target: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            arms: vec![ast::Arm {
                pattern: ast::Pattern::Wildcard,
                guard: Some(empty_zone),
                body: ast::Expr::Literal(ast::Literal::Int(0)),
                span: Span::dummy(),
            }],
        };
        let block = ast::Block {
            stmts: vec![],
            expr: Some(Box::new(branch)),
            span: Span::dummy(),
        };
        let mut ctx = LintContext::new();
        EmptyZoneLint::check_block(&block, &mut ctx);
        assert_eq!(ctx.diagnostics.len(), 1);
    }

    #[test]
    fn test_v0650_collect_expr_idents_walks_cast_target_type() {
        let mut out = std::collections::HashSet::new();
        let expr = ast::Expr::Cast(
            Box::new(ast::Expr::Ident(
                "val".to_string(),
                izel_span::Span::dummy(),
            )),
            ast::Type::Path(vec!["ImportedAlias".to_string()], vec![]),
        );
        super::collect_expr_idents(&expr, &mut out);
        assert!(out.contains("val"));
        assert!(out.contains("ImportedAlias"));
    }

    #[test]
    fn v0740_over_specified_effect_tracks_alloc_and_local_forges() {
        let src = r#"
forge helper() -> i64 { give 1; }
forge log_helper() -> i64 ! io { println("hi"); give 1; }
forge bad_alloc() -> i64 ! io { vec_push(1); box_new(1); give helper(); }
forge good_local() -> i64 ! io { give log_helper(); }
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&module, &mut ctx);
        let warns: Vec<_> = ctx.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(
            warns.iter().any(|m| m.contains("bad_alloc")),
            "got: {warns:?}"
        );
        assert!(
            !warns.iter().any(|m| m.contains("good_local")),
            "got: {warns:?}"
        );
    }

    #[test]
    fn v0750_alloc_box_free_and_nested_forge_effects() {
        let src = r#"
forge good_box() -> i64 ! alloc { box_new(1); give 0; }
forge good_free(p: i64) -> i64 ! alloc { free(p); give 0; }
ward Net {
    forge inner_io() -> i64 ! io { println("x"); give 0; }
    forge caller_io() -> i64 ! io { give inner_io(); }
    forge inner_pure() -> i64 { give 1; }
    forge bad_nested_io() -> i64 ! io { give inner_pure(); }
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&module, &mut ctx);
        let warns: Vec<_> = ctx.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(
            !warns.iter().any(|m| m.contains("good_box")),
            "got: {warns:?}"
        );
        assert!(
            !warns.iter().any(|m| m.contains("good_free")),
            "got: {warns:?}"
        );
        assert!(
            !warns.iter().any(|m| m.contains("caller_io")),
            "got: {warns:?}"
        );
        assert!(
            warns.iter().any(|m| m.contains("bad_nested_io")),
            "got: {warns:?}"
        );
    }

    #[test]
    fn test_v0760_over_specified_effect_mem_str_and_overloaded_methods() {
        let src = r#"
ward A {
    forge run() -> int {
        give 1
    }
}
ward B {
    forge run() -> int ! io {
        println("hi")
        give 2
    }
}
forge uses_mem_only() -> int ! alloc {
    let p = mem_alloc(8)
    give 0
}
forge uses_realloc_calloc() -> int ! alloc {
    let q = realloc(0, 16)
    let r = calloc(1, 8)
    give 0
}
forge uses_str_len(s: str) -> int ! alloc {
    give str_len(s)
}
forge uses_str_byte(s: str) -> int ! alloc {
    give str_byte_at(s, 0)
}
forge calls_overloaded() -> int ! io {
    give run()
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&module, &mut ctx);
        let warns: Vec<_> = ctx.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(
            !warns
                .iter()
                .any(|m| m.contains("uses_mem_only") || m.contains("uses_realloc_calloc")),
            "got: {warns:?}"
        );
        assert!(
            !warns.iter().any(|m| m.contains("calls_overloaded")),
            "got: {warns:?}"
        );
        assert!(
            warns.iter().any(|m| m.contains("uses_str_len")),
            "got: {warns:?}"
        );
        assert!(
            warns.iter().any(|m| m.contains("uses_str_byte")),
            "got: {warns:?}"
        );
    }

    #[test]
    fn test_v0770_mem_read_and_qualified_method_effects() {
        let src = r#"
ward PureW {
    forge run() -> i32 { give 1 }
}
ward LoudW {
    forge run() -> i32 ! io { println("hi"); give 1 }
}
dual PureD {
    forge run() -> i32 { give 1 }
}
weave PureWv {
    forge run() -> i32 { give 1 }
}
weave PureWv for Foo {
    forge run() -> i32 { give 1 }
}
forge bad_mem_read() -> i32 ! alloc {
    give mem_read_i32(0)
}
forge good_mem_alloc() -> i32 ! alloc {
    give mem_alloc(16)
}
forge bad_qualified_ward() -> i32 ! io {
    give PureW::run()
}
forge good_qualified_ward() -> i32 ! io {
    give LoudW::run()
}
forge bad_qualified_dual() -> i32 ! io {
    give PureD::run()
}
forge bad_qualified_impl() -> i32 ! io {
    give Foo::run()
}
forge bad_qualified_weave() -> i32 ! io {
    give PureWv::run()
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            if t.kind == izel_lexer::TokenKind::Eof {
                break;
            }
            tokens.push(t);
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&module, &mut ctx);
        let warns: Vec<_> = ctx.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(
            warns.iter().any(|m| m.contains("bad_mem_read")),
            "got: {warns:?}"
        );
        assert!(
            !warns.iter().any(|m| m.contains("good_mem_alloc")),
            "got: {warns:?}"
        );
        assert!(
            warns.iter().any(|m| m.contains("bad_qualified_ward")),
            "got: {warns:?}"
        );
        assert!(
            !warns.iter().any(|m| m.contains("good_qualified_ward")),
            "got: {warns:?}"
        );
        assert!(
            warns.iter().any(|m| m.contains("bad_qualified_dual")),
            "got: {warns:?}"
        );
        assert!(
            warns.iter().any(|m| m.contains("bad_qualified_impl")),
            "got: {warns:?}"
        );
        assert!(
            warns.iter().any(|m| m.contains("bad_qualified_weave")),
            "got: {warns:?}"
        );

        // Cover single-segment Path callee, Dual non-Forge item, Impl Path target (with non-Forge item), and Impl non-named target
        let dummy = izel_span::Span::dummy();
        let synthetic_mod = ast::Module {
            items: vec![
                ast::Item::Ward(ast::Ward {
                    name: "SynWard".into(),
                    visibility: ast::Visibility::Hidden,
                    items: vec![ast::Item::Shape(ast::Shape {
                        name: "WardInner".into(),
                        visibility: ast::Visibility::Hidden,
                        generic_params: vec![],
                        fields: vec![],
                        invariants: vec![],
                        attributes: vec![],
                        span: dummy,
                    })],
                    attributes: vec![],
                    span: dummy,
                }),
                ast::Item::Dual(ast::Dual {
                    name: "SynDual".into(),
                    visibility: ast::Visibility::Hidden,
                    generic_params: vec![],
                    items: vec![ast::Item::Shape(ast::Shape {
                        name: "Inner".into(),
                        visibility: ast::Visibility::Hidden,
                        generic_params: vec![],
                        fields: vec![],
                        invariants: vec![],
                        attributes: vec![],
                        span: dummy,
                    })],
                    attributes: vec![],
                    span: dummy,
                }),
                ast::Item::Impl(ast::Impl {
                    weave: None,
                    target: ast::Type::Path(vec!["Pkg".into(), "Item".into()], vec![]),
                    items: vec![
                        ast::Item::Forge(ast::Forge {
                            name: "pure_path_m".into(),
                            visibility: ast::Visibility::Hidden,
                            is_flow: false,
                            generic_params: vec![],
                            params: vec![],
                            ret_type: ast::Type::Prim("i64".into()),
                            effects: vec![],
                            requires: vec![],
                            ensures: vec![],
                            body: Some(ast::Block {
                                stmts: vec![],
                                expr: None,
                                span: dummy,
                            }),
                            attributes: vec![],
                            name_span: dummy,
                            span: dummy,
                        }),
                        ast::Item::Alias(ast::Alias {
                            name: "T".into(),
                            visibility: ast::Visibility::Hidden,
                            ty: ast::Type::Prim("i64".into()),
                            attributes: vec![],
                            span: dummy,
                        }),
                    ],
                    attributes: vec![],
                    span: dummy,
                }),
                ast::Item::Impl(ast::Impl {
                    weave: None,
                    target: ast::Type::Optional(Box::new(ast::Type::Prim("i64".into()))),
                    items: vec![],
                    attributes: vec![],
                    span: dummy,
                }),
                ast::Item::Forge(ast::Forge {
                    name: "single_seg_path_caller".into(),
                    visibility: ast::Visibility::Hidden,
                    is_flow: false,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: ast::Type::Prim("i64".into()),
                    effects: vec!["io".into()],
                    requires: vec![],
                    ensures: vec![],
                    body: Some(ast::Block {
                        stmts: vec![ast::Stmt::Expr(ast::Expr::Call(
                            Box::new(ast::Expr::Path(vec!["io_print".into()], vec![])),
                            vec![],
                        ))],
                        expr: None,
                        span: dummy,
                    }),
                    attributes: vec![],
                    name_span: dummy,
                    span: dummy,
                }),
            ],
        };
        let mut ctx2 = LintContext::new();
        OverSpecifiedEffectLint.check(&synthetic_mod, &mut ctx2);
        assert!(
            ctx2.diagnostics.is_empty(),
            "single-segment Path io_print satisfies !io: {:?}",
            ctx2.diagnostics
        );
    }

    #[test]
    fn test_v0780_qualified_builtin_shadowing_and_full_impl_path() {
        let src = r#"
ward Safe {
    forge println() -> i64 { give 0 }
}
impl Pkg::Item {
    forge run() -> i64 { give 1 }
}
forge bad_shadow() -> i64 ! io {
    give Safe::println()
}
forge bad_impl() -> i64 ! io {
    give Pkg::Item::run()
}
forge ext_qualified() -> i64 ! io {
    give OtherPkg::println()
}
"#;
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
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let module = lowerer.lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&module, &mut ctx);
        let diags = ctx.diagnostics;
        let msgs: Vec<String> = diags.iter().map(|d| d.message.clone()).collect();
        assert!(
            msgs.iter().any(|m| m.contains("bad_shadow")),
            "pure Safe::println() must not suppress W0011: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("bad_impl")),
            "pure Pkg::Item::run() must not suppress W0011: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| m.contains("ext_qualified")),
            "external OtherPkg::println() is opaque and must not warn: {msgs:?}"
        );
        let empty_path_mod = ast::Module {
            items: vec![ast::Item::Impl(ast::Impl {
                attributes: vec![],
                weave: None,
                target: ast::Type::Path(vec![], vec![]),
                items: vec![],
                span: izel_span::Span::dummy(),
            })],
        };
        let mut ctx_empty = LintContext::new();
        OverSpecifiedEffectLint.check(&empty_path_mod, &mut ctx_empty);
    }
    #[test]
    fn test_v0790_nested_ward_prefix_and_scoped_sibling_effects() {
        let src = r#"
            forge helper() -> i64 ! io { give 1; }
            ward Outer {
                ward Inner {
                    forge println() -> i64 { give 0; }
                }
            }
            ward W {
                forge helper() -> i64 { give 2; }
                forge caller() -> i64 ! io { give helper(); }
            }
            forge top_caller() -> i64 ! io { give Outer::Inner::println(); }
        "#;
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
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&ast, &mut ctx);
        let diags = ctx.diagnostics;
        let w0011_msgs: Vec<String> = diags
            .iter()
            .filter(|d| d.code.as_deref() == Some("W0011"))
            .map(|d| d.message.clone())
            .collect();
        assert!(
            w0011_msgs.iter().any(|m| m.contains("top_caller")),
            "expected W0011 for top_caller calling pure Outer::Inner::println, got {w0011_msgs:?}"
        );
        assert!(
            w0011_msgs.iter().any(|m| m.contains("caller")),
            "expected W0011 for W::caller calling pure sibling helper, got {w0011_msgs:?}"
        );
    }

    #[test]
    fn test_v0800_relative_qualified_call_in_nested_ward_resolves_effects() {
        let src = r#"
ward Root {
    forge top() -> i64 ! io {
        println("root")
        give 2
    }
}
ward Outer {
    ward Inner {
        forge leaf() -> i64 {
            give 0
        }
        forge noisy() -> i64 ! io {
            println("hi")
            give 1
        }
    }
    forge mid_pure() -> i64 ! io {
        give Inner::leaf()
    }
    forge mid_eff() -> i64 ! io {
        give Inner::noisy()
    }
    forge mid_root() -> i64 ! io {
        give Root::top()
    }
}
"#;
        let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&ast, &mut ctx);
        let w0011_msgs: Vec<String> = ctx
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("W0011"))
            .map(|d| d.message.clone())
            .collect();
        assert!(
            w0011_msgs.iter().any(|m| m.contains("mid_pure")),
            "expected W0011 for Outer::mid_pure calling pure Inner::leaf, got {w0011_msgs:?}"
        );
        assert!(
            !w0011_msgs.iter().any(|m| m.contains("mid_eff")),
            "unexpected W0011 for Outer::mid_eff calling ! io Inner::noisy: {w0011_msgs:?}"
        );
    }

    #[test]
    fn test_v0820_non_path_impl_method_does_not_collide_with_top_level_forge() {
        let src = r#"
forge helper() -> i64 {
    give 1
}
impl [i64] {
    forge helper(self) -> i64 ! io {
        println("slice")
        give 2
    }
}
forge caller() -> i64 ! io {
    give helper()
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&module, &mut ctx);
        assert!(
            ctx.diagnostics.iter().any(|d| d.message.contains("caller")),
            "caller calling pure top-level helper() must still be flagged as over-specified even with effectful impl [i64]::helper: {:?}",
            ctx.diagnostics
        );
    }

    #[test]
    fn test_v0810_member_call_does_not_collide_with_local_pure_forge_and_slice_impl_collected() {
        let src = r#"
forge read() -> i64 { give 0 }
forge use_handle(h: i64) ! io {
    h.read();
}
impl [i64] {
    forge pure_helper() -> i64 { give 1 }
    forge bad_eff() -> i64 ! io { give pure_helper() }
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&ast, &mut ctx);
        let w0011_msgs: Vec<String> = ctx
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("W0011"))
            .map(|d| d.message.clone())
            .collect();
        assert!(
            !w0011_msgs.iter().any(|m| m.contains("use_handle")),
            "method call h.read() must not collide with local pure forge read(): {w0011_msgs:?}"
        );
        assert!(
            w0011_msgs.iter().any(|m| m.contains("bad_eff")),
            "expected W0011 for impl [i64] bad_eff calling pure_helper: {w0011_msgs:?}"
        );
    }

    #[test]
    fn test_v0860_lint_traverses_bridge_items_for_dead_imports() {
        let src = r#"
draw my_types::ExternHandle

bridge "C" {
    forge take_handle(h: ExternHandle) -> int;
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        DeadImportLint.check(&ast, &mut ctx);
        assert!(
            !ctx.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("W0007")),
            "unexpected dead-import warning for type used inside bridge: {:?}",
            ctx.diagnostics
        );
    }

    #[test]
    fn test_v0900_overspecified_effect_lint_traverses_bridge() {
        let src = r#"
            bridge "C" {
                forge ext_pure() -> i32 ! io { give 1 }
            }
            forge caller() -> i32 ! io {
                give ext_pure()
            }
        "#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx = LintContext::new();
        OverSpecifiedEffectLint.check(&module, &mut ctx);
        assert!(
            ctx.diagnostics
                .iter()
                .any(|d| d.message.contains("ext_pure")),
            "expected W0011 on bridge forge ext_pure, got {:?}",
            ctx.diagnostics
        );
    }

    #[test]
    fn test_v0910_nested_unreachable_bool_cmp_and_unused_var_lints() {
        let src = r#"
forge demo(x: i32, flag: bool, xs: i32) {
    seek {
        let a = 1
    } catch e {
        give 1
        let dead = 2
    }
    each item in xs {
        given flag == true {
            let y = 1
        }
    }
    branch x {
        1 given flag == false => 10,
        _ => 20
    }
    seek {
        given flag == true { let z = 1 }
    } catch err {
        given flag == false { let u = 2 }
    }
    helper(flag == true, { let unused_arg = 1; 0 })
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut ctx_u = LintContext::new();
        UnreachableAfterGiveLint.check(&module, &mut ctx_u);
        assert!(
            !ctx_u.diagnostics.is_empty(),
            "expected W0007 in seek catch"
        );

        let mut ctx_b = LintContext::new();
        BooleanComparisonLint.check(&module, &mut ctx_b);
        assert!(
            ctx_b.diagnostics.len() >= 4,
            "expected W0008 in each/branch guard/seek catch: {:?}",
            ctx_b.diagnostics
        );

        let mut ctx_v = LintContext::new();
        UnusedVariableLint.check(&module, &mut ctx_v);
        assert!(
            !ctx_v.diagnostics.is_empty(),
            "expected W0009 in nested blocks"
        );
    }

    #[test]
    fn test_v0920_recursive_lints_cover_underscore_init_cond_iter_and_struct_literal() {
        let src = r#"
shape S { a: bool, b: int }
forge main(flag: bool, xs: int) -> int {
    let _ignored = {
        let dead_inside = 1
        2
    }
    given ({ let dead_cond = 1; flag == true }) {
        let _s = S { a: (flag == false), b: ({ give 1; let dead_after = 2; 3 }) }
    }
    while ({ let dead_w = 1; flag == true }) {
        break
    }
    each x in ({ let dead_it = 1; xs }) {
        let _u = x
    }
    branch xs {
        1 given ({ give 1; true }) => { give 1; let after = 2 },
        _ => { give 0 }
    }
    let _m = (flag == true).to_string()
    let _idx = xs[flag == false]
    give 0
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let ast = lowerer.lower_module(&cst);
        let mut ctx = LintContext::new();
        UnreachableAfterGiveLint.check(&ast, &mut ctx);
        BooleanComparisonLint.check(&ast, &mut ctx);
        UnusedVariableLint.check(&ast, &mut ctx);
        let diags = ctx.diagnostics;
        let codes: Vec<_> = diags.iter().filter_map(|d| d.code.as_deref()).collect();
        assert!(codes.contains(&"W0007"), "expected W0007 in {codes:?}");
        assert!(codes.contains(&"W0008"), "expected W0008 in {codes:?}");
        assert!(codes.contains(&"W0009"), "expected W0009 in {codes:?}");
    }
    #[test]
    fn test_v0930_lint_raw_tide_cast_bind_cascade_assign_target_and_member_field() {
        let sp = Span::dummy();
        let bool_cmp = || {
            ast::Expr::Binary(
                ast::BinaryOp::Eq,
                Box::new(ast::Expr::Ident("x".into(), sp)),
                Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
            )
        };
        let block_with_unreach_and_unused = || ast::Block {
            stmts: vec![
                ast::Stmt::Let {
                    pat: ast::Pattern::Ident("dead_local".into(), false, sp),
                    ty: None,
                    init: Some(bool_cmp()),
                    span: sp,
                },
                ast::Stmt::Expr(ast::Expr::Return(Box::new(ast::Expr::Literal(
                    ast::Literal::Int(1),
                )))),
                ast::Stmt::Expr(ast::Expr::Literal(ast::Literal::Int(2))),
            ],
            expr: None,
            span: sp,
        };
        let stmts = vec![
            ast::Stmt::Let {
                pat: ast::Pattern::Ident("field_shadow".into(), false, sp),
                ty: None,
                init: Some(ast::Expr::Literal(ast::Literal::Int(1))),
                span: sp,
            },
            // Member access .field_shadow must NOT count as using variable `field_shadow`
            ast::Stmt::Expr(ast::Expr::Member(
                Box::new(ast::Expr::Ident("obj".into(), sp)),
                "field_shadow".into(),
                sp,
            )),
            // Assign target contains nested expressions
            ast::Stmt::Assign {
                target: ast::Expr::Index(
                    Box::new(ast::Expr::Ident("arr".into(), sp)),
                    Box::new(ast::Expr::Block(block_with_unreach_and_unused())),
                ),
                expr: ast::Expr::Raw(Box::new(ast::Expr::Tide(Box::new(ast::Expr::Cast(
                    Box::new(ast::Expr::Bind {
                        params: vec![],
                        body: Box::new(ast::Expr::Cascade {
                            expr: Box::new(ast::Expr::Block(block_with_unreach_and_unused())),
                            context: Some(Box::new(bool_cmp())),
                        }),
                    }),
                    ast::Type::Prim("i64".into()),
                ))))),
                span: sp,
            },
            // Cascade without context
            ast::Stmt::Expr(ast::Expr::Cascade {
                expr: Box::new(bool_cmp()),
                context: None,
            }),
        ];
        let module = ast::Module {
            items: vec![ast::Item::Forge(ast::Forge {
                name: "f".into(),
                name_span: sp,
                is_flow: false,
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Prim("void".into()),
                effects: vec![],
                attributes: vec![],
                requires: vec![],
                ensures: vec![],
                body: Some(ast::Block {
                    stmts,
                    expr: None,
                    span: sp,
                }),
                span: sp,
            })],
        };
        let mut ctx7 = LintContext::new();
        UnreachableAfterGiveLint.check(&module, &mut ctx7);
        assert!(ctx7.diagnostics.len() >= 2);

        let mut ctx8 = LintContext::new();
        BooleanComparisonLint.check(&module, &mut ctx8);
        assert!(ctx8.diagnostics.len() >= 4);

        let mut ctx9 = LintContext::new();
        UnusedVariableLint.check(&module, &mut ctx9);
        assert!(
            ctx9.diagnostics
                .iter()
                .any(|d| d.message.contains("field_shadow")),
            "expected unused variable warning for field_shadow: {:?}",
            ctx9.diagnostics
        );
        assert!(
            ctx9.diagnostics
                .iter()
                .any(|d| d.message.contains("dead_local")),
            "expected unused variable warning for dead_local"
        );

        // v0.94.0: W0007 recurses into Expr::Return(inner), Bind params shadow outer vars,
        // and UnusedVariableLint inspects Tuple/Slice/Struct/Or destructuring patterns.
        let inner_unreachable_blk = ast::Block {
            stmts: vec![
                ast::Stmt::Expr(ast::Expr::Return(Box::new(ast::Expr::Literal(
                    ast::Literal::Int(1),
                )))),
                ast::Stmt::Expr(ast::Expr::Literal(ast::Literal::Int(2))),
            ],
            expr: None,
            span: sp,
        };
        let v94_module = ast::Module {
            items: vec![ast::Item::Forge(ast::Forge {
                name: "v94_fn".into(),
                name_span: sp,
                visibility: ast::Visibility::Hidden,
                is_flow: false,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Prim("int".into()),
                effects: vec![],
                requires: vec![],
                ensures: vec![],
                attributes: vec![],
                body: Some(ast::Block {
                    stmts: vec![
                        ast::Stmt::Let {
                            pat: ast::Pattern::Tuple(vec![
                                ast::Pattern::Ident("tup_unused".into(), false, sp),
                                ast::Pattern::Slice(vec![ast::Pattern::Ident(
                                    "sl_unused".into(),
                                    false,
                                    sp,
                                )]),
                                ast::Pattern::Struct {
                                    path: ast::Type::Prim("P".into()),
                                    fields: vec![(
                                        "f".into(),
                                        ast::Pattern::Ident("st_unused".into(), false, sp),
                                    )],
                                },
                                ast::Pattern::Or(vec![
                                    ast::Pattern::Ident("or_unused".into(), false, sp),
                                    ast::Pattern::Ident("or_unused".into(), false, sp),
                                    ast::Pattern::Wildcard,
                                ]),
                            ]),
                            ty: None,
                            init: Some(ast::Expr::Literal(ast::Literal::Int(0))),
                            span: sp,
                        },
                        ast::Stmt::Let {
                            pat: ast::Pattern::Ident("shadowed".into(), false, sp),
                            ty: None,
                            init: Some(ast::Expr::Literal(ast::Literal::Int(1))),
                            span: sp,
                        },
                        ast::Stmt::Expr(ast::Expr::Bind {
                            params: vec!["shadowed".into()],
                            body: Box::new(ast::Expr::Ident("shadowed".into(), sp)),
                        }),
                        ast::Stmt::Expr(ast::Expr::Return(Box::new(ast::Expr::Block(
                            inner_unreachable_blk,
                        )))),
                    ],
                    expr: None,
                    span: sp,
                }),
                span: sp,
            })],
        };
        let mut ctx7 = LintContext::new();
        UnreachableAfterGiveLint.check(&v94_module, &mut ctx7);
        assert!(
            !ctx7.diagnostics.is_empty(),
            "expected W0007 inside Expr::Return(inner)"
        );
        let mut ctx9b = LintContext::new();
        UnusedVariableLint.check(&v94_module, &mut ctx9b);
        for expected in [
            "tup_unused",
            "sl_unused",
            "st_unused",
            "or_unused",
            "shadowed",
        ] {
            assert!(
                ctx9b
                    .diagnostics
                    .iter()
                    .any(|d| d.message.contains(expected)),
                "expected unused warning for {expected}: {:?}",
                ctx9b.diagnostics
            );
        }
    }

    #[test]
    fn test_v0950_lint_array_expr_traversal() {
        let src = r#"
forge emit_io() ! io {
    let items = [println("hi"), 1]
    let x = items
    let _ = [{ x = x }]
}
"#;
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
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mgr = default_lint_manager();
        let diags = mgr.run(&module);
        assert!(
            !diags.iter().any(|d| d.code.as_deref() == Some("W0011")),
            "println inside array literal must satisfy !io: {diags:?}"
        );
        assert!(
            diags.iter().any(|d| d.code.as_deref() == Some("W0006")),
            "expected W0006 self-assign inside array literal: {diags:?}"
        );
    }

    #[test]
    fn test_v0960_lint_array_repeat_and_bridge() {
        let src = r#"
bridge "C" {
    forge c_fn(x: i32) -> i32
}
forge helper(v: i32) -> i32 {
    v
}
forge main() ! io {
    let a = 1
    let r = [helper(a); 3]
    let _ = [{ a = a }; 2]
    let _ = [println("hi"); 2]
    let _ = r
}
"#;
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
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mgr = default_lint_manager();
        let diags = mgr.run(&module);
        assert!(
            diags.iter().any(|d| d.code.as_deref() == Some("W0006")),
            "expected W0006 inside ArrayRepeat: {diags:?}"
        );
        let _ = collect_fixits(&module, src);
    }

    #[test]
    fn test_v0970_lints_traverse_array_and_array_repeat() {
        let src = r#"
forge main() -> i32 {
    let x = true
    let a = [{ give 0; let dead1 = 1; }, { give 0; let dead2 = 2; }]
    let b = [{ give 0; let dead3 = 3; }; 2]
    let c = [x == true]
    let d = [x == false; 2]
    let e = [{ let unused1 = 1; 0 }]
    let f = [{ let unused2 = 2; 0 }; 2]
    give 0
}
"#;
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
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mgr = default_lint_manager();
        let diags = mgr.run(&module);
        let codes: Vec<_> = diags.iter().filter_map(|d| d.code.as_deref()).collect();
        assert!(
            codes.contains(&"W0007"),
            "expected W0007 in array/repeat: {codes:?}"
        );
        assert!(
            codes.contains(&"W0008"),
            "expected W0008 in array/repeat: {codes:?}"
        );
        assert!(
            codes.contains(&"W0009"),
            "expected W0009 in array/repeat: {codes:?}"
        );
    }

    #[test]
    fn test_v01090_unused_variable_shadowing_stops_scan() {
        let run = |src: &str| {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lexer.next_token();
                let is_eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if is_eof {
                    break;
                }
            }
            let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
            let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
            default_lint_manager().run(&module)
        };
        let diags = run("forge main() -> int {\n    let x = 1\n    let x = 2\n    give x\n}\n");
        let unused: Vec<_> = diags
            .iter()
            .filter(|d| d.code.as_deref() == Some("W0009"))
            .collect();
        assert_eq!(
            unused.len(),
            1,
            "first shadowed `x` must be reported unused: {diags:?}"
        );

        let diags_used =
            run("forge main() -> int {\n    let x = 1\n    let x = x + 1\n    give x\n}\n");
        assert!(
            !diags_used
                .iter()
                .any(|d| d.code.as_deref() == Some("W0009")),
            "shadowing init reading prior `x` must count as a use: {diags_used:?}"
        );
    }
    #[test]
    fn test_v0111_draw_module_and_wildcard_not_duplicate() {
        let run = |src: &str| {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lexer.next_token();
                let is_eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if is_eof {
                    break;
                }
            }
            let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
            let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
            default_lint_manager().run(&module)
        };
        let diags = run("draw std/io
draw std/io/*
forge main() -> int { give 0 }
");
        assert!(
            !diags.iter().any(|d| d.code.as_deref() == Some("W0010")),
            "draw std/io and draw std/io/* must not collide as duplicate: {diags:?}"
        );

        let dup_wild = run("draw std/io/*
draw std/io/*
forge main() -> int { give 0 }
");
        assert!(
            dup_wild.iter().any(|d| d.code.as_deref() == Some("W0010")),
            "duplicate wildcard draw must still trigger W0010: {dup_wild:?}"
        );
    }

    #[test]
    fn test_v01120_self_recursive_unused_effect_emits_w0011() {
        let src = "forge rec(n: i32) -> i32 ! io { given n <= 0 { give 0 } give rec(n - 1) }";
        let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let is_eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if is_eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let diags = default_lint_manager().run(&module);
        assert!(diags.iter().any(|d| d.code.as_deref() == Some("W0011")));
    }
}
