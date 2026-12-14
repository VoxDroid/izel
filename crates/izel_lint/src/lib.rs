use izel_diagnostics::Diagnostic;
use izel_parser::ast;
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
            ast::Item::Weave(w) => {
                for m in &w.methods {
                    f(&ast::Item::Forge(m.clone()));
                }
            }
            _ => {}
        }
    }
}

/// An example lint that does nothing (can be expanded).
pub struct NoOpLint;

impl<AST> Lint<AST> for NoOpLint {
    fn name(&self) -> &str {
        "no_op"
    }

    fn check(&self, _ast: &AST, _context: &mut LintContext) {}
}

/// Reports non-snake_case `forge` names across modules, wards, and duals.
pub struct SnakeCaseForgeLint;

impl Lint<ast::Module> for SnakeCaseForgeLint {
    fn name(&self) -> &str {
        "snake_case_forge"
    }

    fn check(&self, module: &ast::Module, context: &mut LintContext) {
        visit_items(&module.items, &mut |item| {
            if let ast::Item::Forge(f) = item {
                if f.name.chars().any(|c| c.is_ascii_uppercase()) {
                    context.report(izel_diagnostics::warning(format!(
                        "forge '{}' should use snake_case naming",
                        f.name
                    )));
                }
            }
        });
    }
}

/// Reports `forge` definitions with an empty body block.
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
                            izel_diagnostics::warning(format!(
                                "forge '{}' has an empty body",
                                f.name
                            ))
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

/// Reports type declarations (`shape`, `scroll`, `weave`, `dual`) that do not start with an uppercase letter.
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
                    izel_diagnostics::warning(format!(
                        "{kind} '{name}' should use PascalCase naming"
                    ))
                    .with_labels(vec![izel_diagnostics::primary_label(
                        span,
                        "expected PascalCase identifier",
                    )]),
                );
            }
        });
    }
}

/// Reports duplicate parameter names in a `forge` signature.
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
                            izel_diagnostics::warning(format!(
                                "forge '{}' has duplicate parameter '{}'",
                                f.name, p.name
                            ))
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

/// Reports empty `zone` blocks inside `forge` bodies.
pub struct EmptyZoneLint;

impl EmptyZoneLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        for stmt in &block.stmts {
            if let ast::Stmt::Expr(expr) = stmt {
                Self::check_expr(expr, context);
            }
        }
        if let Some(expr) = &block.expr {
            Self::check_expr(expr, context);
        }
    }

    fn check_expr(expr: &ast::Expr, context: &mut LintContext) {
        if let ast::Expr::Zone { name, body } = expr {
            if body.stmts.is_empty() && body.expr.is_none() {
                context.report(izel_diagnostics::warning(format!(
                    "zone '{name}' has an empty body"
                )));
            } else {
                Self::check_block(body, context);
            }
        }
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

/// Reports redundant self-assignments (`x = x`) inside `forge` bodies.
pub struct SelfAssignLint;

impl SelfAssignLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        for stmt in &block.stmts {
            if let ast::Stmt::Assign {
                target: ast::Expr::Ident(lhs, _),
                expr: ast::Expr::Ident(rhs, _),
                ..
            } = stmt
            {
                if lhs == rhs {
                    context.report(izel_diagnostics::warning(format!(
                        "redundant self-assignment to '{lhs}'"
                    )));
                }
            }
        }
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

/// Reports statements appearing after an unconditional `give` in a block.
pub struct UnreachableAfterGiveLint;

impl UnreachableAfterGiveLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        let mut saw_give = false;
        for stmt in &block.stmts {
            if saw_give {
                context.report(izel_diagnostics::warning(
                    "unreachable statement after `give`",
                ));
                break;
            }
            if let ast::Stmt::Expr(ast::Expr::Return(_)) = stmt {
                saw_give = true;
            }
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

/// Reports redundant comparisons with boolean literals (`x == true`, `flag != false`).
pub struct BooleanComparisonLint;

impl BooleanComparisonLint {
    fn check_block(block: &ast::Block, context: &mut LintContext) {
        for stmt in &block.stmts {
            match stmt {
                ast::Stmt::Expr(expr) | ast::Stmt::Assign { expr, .. } => {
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
                        context.report(izel_diagnostics::warning(format!(
                            "redundant comparison with boolean literal '{b}'"
                        )));
                    } else if let ast::Expr::Literal(ast::Literal::Bool(b)) = rhs.as_ref() {
                        context.report(izel_diagnostics::warning(format!(
                            "redundant comparison with boolean literal '{b}'"
                        )));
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
            ast::Expr::Return(inner) => Self::check_expr(inner, context),
            ast::Expr::Zone { body, .. } | ast::Expr::Block(body) => {
                Self::check_block(body, context);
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
    manager
}
