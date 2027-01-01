#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![allow(clippy::match_like_matches_macro)]
use std::cell::RefCell;
use std::collections::HashMap;

use izel_lexer::TokenKind;
use izel_parser::ast;
use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
use izel_span::Span;

pub mod elaboration;

const MAX_LOWER_DEPTH: usize = 256;

pub struct Lowerer<'a> {
    source: &'a str,
    macros: RefCell<HashMap<String, ast::MacroDecl>>,
    depth: std::cell::Cell<usize>,
}

impl<'a> Lowerer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source,
            macros: RefCell::new(HashMap::new()),
            depth: std::cell::Cell::new(0),
        }
    }

    pub fn lower_module(&self, node: &SyntaxNode) -> ast::Module {
        let mut items = Vec::new();
        for child in &node.children {
            if let SyntaxElement::Node(child_node) = child {
                items.extend(self.lower_item(child_node));
            }
        }
        ast::Module { items }
    }

    pub fn lower_item(&self, node: &SyntaxNode) -> Vec<ast::Item> {
        let cur = self.depth.get();
        if cur >= MAX_LOWER_DEPTH {
            return Vec::new();
        }
        self.depth.set(cur + 1);
        let res = self.lower_item_inner(node);
        self.depth.set(cur);
        res
    }

    fn lower_item_inner(&self, node: &SyntaxNode) -> Vec<ast::Item> {
        let mut results = Vec::new();
        match node.kind {
            NodeKind::ForgeDecl => results.push(ast::Item::Forge(self.lower_forge(node))),
            NodeKind::ShapeDecl => results.push(ast::Item::Shape(self.lower_shape(node))),
            NodeKind::ScrollDecl => results.push(ast::Item::Scroll(self.lower_scroll(node))),
            NodeKind::WeaveDecl => results.push(ast::Item::Weave(self.lower_weave(node))),
            NodeKind::WardDecl => results.push(ast::Item::Ward(self.lower_ward(node))),
            NodeKind::DualDecl => {
                let (dual, generated_test) = self.lower_dual(node);
                results.push(ast::Item::Dual(dual));
                results.extend(generated_test);
            }
            NodeKind::DrawDecl => results.push(ast::Item::Draw(self.lower_draw(node))),
            NodeKind::ImplBlock => results.push(ast::Item::Impl(self.lower_impl(node))),
            NodeKind::TypeAlias => results.push(ast::Item::Alias(self.lower_alias(node))),
            NodeKind::MacroDecl => {
                let m = self.lower_macro(node);
                self.macros.borrow_mut().insert(m.name.clone(), m.clone());
                results.push(ast::Item::Macro(m));
            }
            NodeKind::StaticDecl => results.push(ast::Item::Static(self.lower_static(node))),
            NodeKind::EchoDecl => results.push(ast::Item::Echo(self.lower_echo(node))),
            NodeKind::BridgeDecl => results.push(ast::Item::Bridge(self.lower_bridge(node))),
            _ => {}
        }
        results
    }
    fn lower_visibility(&self, node: &SyntaxNode) -> ast::Visibility {
        let mut children_iter = node.children.iter();
        while let Some(child) = children_iter.next() {
            if let SyntaxElement::Token(t) = child {
                match t.kind {
                    TokenKind::Open => return ast::Visibility::Open,
                    TokenKind::Hidden => return ast::Visibility::Hidden,
                    TokenKind::Pkg => {
                        // Check for pkg(path)
                        let mut path = Vec::new();
                        let mut lookahead = children_iter.clone();
                        if let Some(SyntaxElement::Token(next)) = lookahead.next() {
                            if next.kind == TokenKind::OpenParen {
                                children_iter.next(); // consume (
                                for item in children_iter.by_ref() {
                                    if let SyntaxElement::Token(tok) = item {
                                        if tok.kind == TokenKind::CloseParen {
                                            break;
                                        }
                                        if tok.kind == TokenKind::Ident {
                                            path.push(
                                                self.source[tok.span.lo.0 as usize
                                                    ..tok.span.hi.0 as usize]
                                                    .to_string(),
                                            );
                                        }
                                    }
                                }
                                return ast::Visibility::PkgPath(path);
                            }
                        }
                        return ast::Visibility::Pkg;
                    }
                    _ => {}
                }
            } else if matches!(
                child,
                SyntaxElement::Node(n)
                    if !matches!(n.kind, NodeKind::Attribute | NodeKind::Attributes)
            ) {
                // Visibility keywords are tokens, if we hit a node (like Forge keyword) we've passed visibility
                break;
            }
        }
        ast::Visibility::Hidden
    }

    fn lower_echo(&self, node: &SyntaxNode) -> ast::Echo {
        let mut body = ast::Block {
            stmts: Vec::new(),
            expr: None,
            span: node.span(),
        };
        let mut attributes = Vec::new();
        for child in &node.children {
            if let SyntaxElement::Node(n) = child {
                match n.kind {
                    NodeKind::Block => body = self.lower_block(n),
                    NodeKind::Attribute => attributes.push(self.lower_attribute(n)),
                    _ => {}
                }
            }
        }
        ast::Echo {
            body,
            attributes,
            span: node.span(),
        }
    }

    fn lower_macro(&self, node: &SyntaxNode) -> ast::MacroDecl {
        let mut name = String::new();
        let mut params = Vec::new();
        let mut attributes = Vec::new();
        let mut body = ast::Block {
            stmts: vec![],
            expr: None,
            span: node.span(),
        };

        let mut saw_macro_keyword = false;
        let mut expect_param = false;
        let mut param_variadic = false;

        for child in &node.children {
            match child {
                SyntaxElement::Token(t) => match t.kind {
                    TokenKind::Macro => {
                        saw_macro_keyword = true;
                    }
                    TokenKind::Ident if saw_macro_keyword => {
                        name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                        saw_macro_keyword = false;
                    }
                    TokenKind::OpenParen | TokenKind::OpenBracket | TokenKind::Comma => {
                        expect_param = true;
                        param_variadic = false;
                    }
                    TokenKind::DotDot => {
                        param_variadic = true;
                        expect_param = true;
                    }
                    TokenKind::Ident if expect_param => {
                        params.push(ast::MacroParam {
                            name: self.source[t.span.lo.0 as usize..t.span.hi.0 as usize]
                                .to_string(),
                            is_variadic: param_variadic,
                            span: t.span,
                        });
                        expect_param = false;
                        param_variadic = false;
                    }
                    _ => {}
                },
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Block => {
                    body = self.lower_block(n);
                }
                _ => {}
            }
        }

        ast::MacroDecl {
            name,
            params,
            body,
            attributes,
            span: node.span(),
        }
    }

    fn lower_bridge(&self, node: &SyntaxNode) -> ast::Bridge {
        let mut abi = None;
        let mut items = Vec::new();
        let mut attributes = Vec::new();
        for child in &node.children {
            if let SyntaxElement::Token(t) = child {
                if matches!(t.kind, TokenKind::Str { .. }) {
                    abi = Some(
                        self.source[t.span.lo.0 as usize..t.span.hi.0 as usize]
                            .trim_matches('"')
                            .to_string(),
                    );
                }
            }
            if let SyntaxElement::Node(n) = child {
                match n.kind {
                    NodeKind::Attribute => attributes.push(self.lower_attribute(n)),
                    NodeKind::ForgeDecl | NodeKind::ShapeDecl | NodeKind::StaticDecl => {
                        items.extend(self.lower_item(n));
                    }
                    _ => {}
                }
            }
        }
        ast::Bridge {
            abi,
            items,
            attributes,
            span: node.span(),
        }
    }

    fn lower_forge(&self, node: &SyntaxNode) -> ast::Forge {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut name_span = node.span(); // Default to node span, will be updated if ident found
        let mut is_flow = false;
        let mut params = Vec::new();
        let mut ret_type = ast::Type::Prim("void".to_string());
        let mut body = None;
        let mut generic_params = Vec::new();

        let mut effects = Vec::new();
        let mut attributes = Vec::new();

        for child in &node.children {
            match child {
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(token) if token.kind == TokenKind::Flow => {
                    is_flow = true;
                }
                SyntaxElement::Token(token) if self.is_naming_ident(token.kind) => {
                    name =
                        self.source[token.span.lo.0 as usize..token.span.hi.0 as usize].to_string();
                    name_span = token.span; // Capture the span of the name token
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::GenericParams => {
                    generic_params = self.lower_generic_params(n);
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::ParamPart => {
                    // Parse parameter entries in declaration order.
                    params.push(self.lower_param(n));
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Effect => {
                    effects.push(self.lower_effect(n));
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Block => {
                    body = Some(self.lower_block(n));
                }
                // Remaining child node is the return type (GenericParams/ParamPart/Effect/Block matched above)
                SyntaxElement::Node(n) => {
                    ret_type = self.lower_type(n);
                }
                _ => {}
            }
        }

        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        for attr in &attributes {
            if attr.name == "requires" {
                requires.extend(attr.args.clone());
            } else if attr.name == "ensures" {
                ensures.extend(attr.args.clone());
            }
        }

        ast::Forge {
            name,
            name_span, // Add name_span here
            visibility,
            is_flow,
            generic_params,
            params,
            ret_type,
            effects,
            attributes,
            requires,
            ensures,
            body,
            span: node.span(),
        }
    }

    fn lower_shape(&self, node: &SyntaxNode) -> ast::Shape {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut fields = Vec::new();
        let mut generic_params = Vec::new();
        let mut attributes = Vec::new();
        let mut invariants = Vec::new();

        for child in &node.children {
            match child {
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(token) if self.is_naming_ident(token.kind) => {
                    name =
                        self.source[token.span.lo.0 as usize..token.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::GenericParams => {
                    generic_params = self.lower_generic_params(n);
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Field => {
                    fields.push(self.lower_field(n));
                }
                _ => {}
            }
        }

        // Extract #[invariant] attributes into invariants
        let mut non_invariant_attrs = Vec::new();
        for attr in attributes {
            if attr.name == "invariant" {
                invariants.extend(attr.args);
            } else {
                non_invariant_attrs.push(attr);
            }
        }

        ast::Shape {
            name,
            visibility,
            generic_params,
            fields,
            attributes: non_invariant_attrs,
            invariants,
            span: node.span(),
        }
    }

    fn lower_field(&self, node: &SyntaxNode) -> ast::Field {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut ty = ast::Type::Error;

        for child in &node.children {
            match child {
                SyntaxElement::Token(token) if self.is_naming_ident(token.kind) => {
                    name =
                        self.source[token.span.lo.0 as usize..token.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n) => {
                    ty = self.lower_type(n);
                }
                _ => {}
            }
        }

        ast::Field {
            name,
            visibility,
            ty,
            span: node.span(),
        }
    }

    fn lower_dual(&self, node: &SyntaxNode) -> (ast::Dual, Option<ast::Item>) {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut generic_params = Vec::new();
        let mut items = Vec::new();
        let mut attributes = Vec::new();
        let mut fields = Vec::new();
        let mut is_shape = false;

        for child in &node.children {
            match child {
                SyntaxElement::Token(token) => {
                    if token.kind == TokenKind::Shape {
                        is_shape = true;
                    } else if self.is_naming_ident(token.kind) {
                        name = self.source[token.span.lo.0 as usize..token.span.hi.0 as usize]
                            .to_string();
                    }
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::GenericParams => {
                    generic_params = self.lower_generic_params(n);
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Field => {
                    fields.push(self.lower_field(n));
                }
                SyntaxElement::Node(n) => {
                    // Try to lower any enclosed item like a forge declaration
                    items.extend(self.lower_item(n));
                }
            }
        }

        if is_shape {
            items.insert(
                0,
                ast::Item::Shape(ast::Shape {
                    name: name.clone(),
                    visibility: visibility.clone(),
                    generic_params: generic_params.clone(),
                    fields,
                    attributes: vec![],
                    invariants: vec![],
                    span: node.span(),
                }),
            );
        }

        let mut dual = ast::Dual {
            name,
            visibility,
            generic_params,
            items,
            attributes,
            span: node.span(),
        };

        let generated_test = elaboration::elaborate_dual(&mut dual);

        (dual, generated_test)
    }

    fn lower_generic_params(&self, node: &SyntaxNode) -> Vec<ast::GenericParam> {
        let mut params = Vec::new();
        for child in &node.children {
            if let SyntaxElement::Node(n) = child {
                if n.kind == NodeKind::GenericParam {
                    params.push(self.lower_generic_param(n));
                }
            }
        }
        params
    }

    fn lower_generic_param(&self, node: &SyntaxNode) -> ast::GenericParam {
        let mut name = String::new();
        let mut bounds = Vec::new();
        let mut in_bounds = false;

        for child in &node.children {
            if let SyntaxElement::Token(t) = child {
                match t.kind {
                    TokenKind::Ident if in_bounds => {
                        bounds.push(
                            self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                        );
                    }
                    TokenKind::Ident => {
                        name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                    }
                    TokenKind::Colon => in_bounds = true,
                    _ => {}
                }
            }
        }

        ast::GenericParam {
            name,
            bounds,
            span: node.span(),
        }
    }

    fn lower_param(&self, node: &SyntaxNode) -> ast::Param {
        let mut name = String::new();
        let mut ty = ast::Type::Error;
        let mut default_value = None;
        let mut is_variadic = false;

        let mut name_span = node.span();
        let mut i = 0;
        while i < node.children.len() {
            match &node.children[i] {
                SyntaxElement::Token(token) if token.kind == TokenKind::DotDot => {
                    is_variadic = true;
                }
                SyntaxElement::Token(token)
                    if self.is_naming_ident(token.kind) || token.kind == TokenKind::SelfKw =>
                {
                    name =
                        self.source[token.span.lo.0 as usize..token.span.hi.0 as usize].to_string();
                    name_span = token.span;
                }
                SyntaxElement::Node(n)
                    if n.kind == NodeKind::Type
                        || n.kind == NodeKind::PointerType
                        || n.kind == NodeKind::OptionalType
                        || n.kind == NodeKind::SliceType
                        || n.kind == NodeKind::Ident
                        || n.kind == NodeKind::PathExpr =>
                {
                    ty = self.lower_type(n);
                }
                SyntaxElement::Token(token) if token.kind == TokenKind::Equal => {
                    i += 1;
                    while i < node.children.len() {
                        if let SyntaxElement::Node(n) = &node.children[i] {
                            default_value = Some(self.lower_expr(n));
                            break;
                        }
                        i += 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }

        ast::Param {
            name,
            ty,
            default_value,
            is_variadic,
            span: name_span,
        }
    }

    fn lower_arg(&self, node: &SyntaxNode) -> ast::Arg {
        let mut label = None;
        let mut value = None;

        let mut i = 0;
        while i < node.children.len() {
            match &node.children[i] {
                SyntaxElement::Token(t) if self.is_naming_ident(t.kind) => {
                    // Check if it's followed by a colon
                    let mut is_label = false;
                    let mut next = i + 1;
                    while next < node.children.len() {
                        match &node.children[next] {
                            SyntaxElement::Token(tt)
                                if tt.kind == TokenKind::Whitespace
                                    || tt.kind == TokenKind::Comment =>
                            {
                                next += 1;
                                continue;
                            }
                            SyntaxElement::Token(tt) if tt.kind == TokenKind::Colon => {
                                is_label = true;
                            }
                            _ => {}
                        }
                        break;
                    }
                    if is_label {
                        label = Some(
                            self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                        );
                        i = next; // Skip colon
                    }
                }
                SyntaxElement::Node(n) => {
                    value = Some(self.lower_expr(n));
                }
                _ => {}
            }
            i += 1;
        }

        ast::Arg {
            label,
            value: value.unwrap_or(ast::Expr::Literal(ast::Literal::Nil)),
            span: node.span(),
        }
    }

    fn lower_block(&self, node: &SyntaxNode) -> ast::Block {
        let mut stmts = Vec::new();
        let mut last_expr = None;

        // Find the last node that is not a brace or trivia
        let mut last_node_idx = None;
        for (i, child) in node.children.iter().enumerate().rev() {
            match child {
                SyntaxElement::Node(_) => {
                    last_node_idx = Some(i);
                    break;
                }
                SyntaxElement::Token(t)
                    if t.kind != TokenKind::CloseBrace
                        && t.kind != TokenKind::Whitespace
                        && t.kind != TokenKind::Comment =>
                {
                    break; // It's a token, so the last thing is not an expression
                }
                _ => {}
            }
        }

        for (i, child) in node.children.iter().enumerate() {
            if let SyntaxElement::Node(n) = child {
                if Some(i) == last_node_idx
                    && n.kind != NodeKind::LetStmt
                    && n.kind != NodeKind::AssignStmt
                    && n.kind != NodeKind::GiveStmt
                {
                    let expr_node = if n.kind == NodeKind::ExprStmt {
                        let mut extracted = n;
                        for c in &n.children {
                            if let SyntaxElement::Node(cn) = c {
                                extracted = cn;
                                break;
                            }
                        }
                        extracted
                    } else {
                        n
                    };
                    last_expr = Some(Box::new(self.lower_expr(expr_node)));
                } else {
                    stmts.push(self.lower_stmt(n));
                }
            }
        }
        ast::Block {
            stmts,
            expr: last_expr,
            span: node.span(),
        }
    }

    fn lower_stmt(&self, node: &SyntaxNode) -> ast::Stmt {
        match node.kind {
            NodeKind::LetStmt => {
                let mut pat = ast::Pattern::Wildcard;
                let mut ty = None;
                let mut init = None;
                let mut found_eq = false;
                let mut found_colon = false;
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) => {
                            if t.kind == TokenKind::Equal {
                                found_eq = true;
                            } else if t.kind == TokenKind::Colon {
                                found_colon = true;
                            }
                        }
                        SyntaxElement::Node(n) => {
                            if found_eq {
                                init = Some(self.lower_expr(n));
                            } else if found_colon {
                                ty = Some(self.lower_type(n));
                            } else if n.kind == NodeKind::Pattern {
                                pat = self.lower_pattern(n);
                            }
                        }
                    }
                }
                ast::Stmt::Let {
                    pat,
                    ty,
                    init,
                    span: node.span(),
                }
            }
            NodeKind::AssignStmt => {
                let mut target = None;
                let mut expr = None;
                let mut found_eq = false;
                let mut compound_op = None;

                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) if t.kind == TokenKind::Equal => {
                            found_eq = true;
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::PlusEqual => {
                            found_eq = true;
                            compound_op = Some(ast::BinaryOp::Add);
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::MinusEqual => {
                            found_eq = true;
                            compound_op = Some(ast::BinaryOp::Sub);
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::StarEqual => {
                            found_eq = true;
                            compound_op = Some(ast::BinaryOp::Mul);
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::SlashEqual => {
                            found_eq = true;
                            compound_op = Some(ast::BinaryOp::Div);
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::PercentEqual => {
                            found_eq = true;
                            compound_op = Some(ast::BinaryOp::Rem);
                        }
                        SyntaxElement::Node(n) if !found_eq => {
                            target = Some(self.lower_expr(n));
                        }
                        SyntaxElement::Node(n) => {
                            expr = Some(self.lower_expr(n));
                        }
                        _ => {}
                    }
                }

                let lhs = target.unwrap_or(ast::Expr::Literal(ast::Literal::Nil));
                let rhs = expr.unwrap_or(ast::Expr::Literal(ast::Literal::Nil));
                let final_expr = match compound_op {
                    Some(op) => ast::Expr::Binary(op, Box::new(lhs.clone()), Box::new(rhs)),
                    None => rhs,
                };
                ast::Stmt::Assign {
                    target: lhs,
                    expr: final_expr,
                    span: node.span(),
                }
            }
            NodeKind::GiveStmt => {
                let mut expr = None;
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        expr = Some(self.lower_expr(n));
                        break;
                    }
                }
                ast::Stmt::Expr(ast::Expr::Return(Box::new(
                    expr.unwrap_or(ast::Expr::Literal(ast::Literal::Nil)),
                )))
            }
            NodeKind::ExprStmt => {
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        return ast::Stmt::Expr(self.lower_expr(n));
                    }
                }
                ast::Stmt::Expr(ast::Expr::Literal(ast::Literal::Nil))
            }
            _ => ast::Stmt::Expr(self.lower_expr(node)),
        }
    }

    pub fn lower_type(&self, node: &SyntaxNode) -> ast::Type {
        let cur = self.depth.get();
        if cur >= MAX_LOWER_DEPTH {
            return ast::Type::Error;
        }
        self.depth.set(cur + 1);
        let res = self.lower_type_inner(node);
        self.depth.set(cur);
        res
    }

    fn lower_type_inner(&self, node: &SyntaxNode) -> ast::Type {
        match node.kind {
            NodeKind::OptionalType => {
                let inner = node
                    .children
                    .iter()
                    .find_map(|c| match c {
                        SyntaxElement::Node(n) => Some(self.lower_type(n)),
                        _ => None,
                    })
                    .unwrap_or(ast::Type::Error);
                ast::Type::Optional(Box::new(inner))
            }
            NodeKind::PointerType => {
                let mut is_mut = false;
                let mut ty = ast::Type::Error;
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t)
                            if t.kind == TokenKind::Tilde
                                || t.kind == TokenKind::AmpersandTilde =>
                        {
                            is_mut = true
                        }
                        SyntaxElement::Node(n) => ty = self.lower_type(n),
                        _ => {}
                    }
                }
                ast::Type::Pointer(Box::new(ty), is_mut)
            }
            NodeKind::SliceType => {
                let mut inner = ast::Type::Error;
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        inner = self.lower_type(n);
                        break;
                    }
                }
                ast::Type::Slice(Box::new(inner))
            }
            NodeKind::CallExpr | NodeKind::Ident | NodeKind::PathExpr | NodeKind::Type => {
                if node.kind == NodeKind::PathExpr {
                    return self.lower_type_path(node);
                }
                // Check if it's Witness<P> desugared or similar
                let mut name = String::new();
                let mut path_segments = Vec::new();
                let mut args = Vec::new();
                let mut trailing_args = Vec::new();

                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) if self.is_naming_ident(t.kind) => {
                            name =
                                self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                            trailing_args.clear();
                        }
                        SyntaxElement::Node(n) if n.kind == NodeKind::GenericArgs => {
                            let ga = self.lower_generic_args(n);
                            trailing_args.extend(ga.iter().cloned());
                            args.extend(ga);
                        }
                        SyntaxElement::Node(n)
                            if n.kind == NodeKind::Ident || n.kind == NodeKind::PathExpr =>
                        {
                            self.collect_type_path_segments(
                                n,
                                &mut path_segments,
                                &mut args,
                                &mut trailing_args,
                            );
                        }
                        _ => {}
                    }
                }

                if path_segments.len() == 1 {
                    name = path_segments.pop().unwrap();
                } else if path_segments.len() > 1 {
                    if path_segments == ["std", "Witness"]
                        && args.len() == 1
                        && trailing_args.len() == 1
                    {
                        return ast::Type::Witness(Box::new(trailing_args[0].clone()));
                    }
                    return ast::Type::Path(path_segments, args);
                }

                if name == "Witness" && args.len() == 1 {
                    return ast::Type::Witness(Box::new(args[0].clone()));
                }

                // If we have generic args, preserve them as a Path type
                // so the typeck layer can resolve parameterized types (e.g., NonZero<i32>)
                if !args.is_empty() && !name.is_empty() {
                    return ast::Type::Path(vec![name], args);
                }

                ast::Type::Prim(if name.is_empty() {
                    "Error".to_string()
                } else {
                    name.clone()
                })
            }
            NodeKind::UnaryExpr => {
                let mut is_cascade = false;
                let mut inner = ast::Type::Error;
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) if t.kind == TokenKind::Bang => is_cascade = true,
                        SyntaxElement::Node(n) => inner = self.lower_type(n),
                        _ => {}
                    }
                }
                if is_cascade {
                    ast::Type::Cascade(Box::new(inner))
                } else {
                    ast::Type::Error
                }
            }
            _ => ast::Type::Error,
        }
    }

    pub fn lower_pattern(&self, node: &SyntaxNode) -> ast::Pattern {
        let cur = self.depth.get();
        if cur >= MAX_LOWER_DEPTH {
            return ast::Pattern::Wildcard;
        }
        self.depth.set(cur + 1);
        let res = self.lower_pattern_inner(node);
        self.depth.set(cur);
        res
    }

    fn decode_byte_str_literal(text: &str) -> Vec<u8> {
        if let Some(rest) = text.strip_prefix("br") {
            let hashes = rest.bytes().take_while(|&b| b == b'#').count();
            let after_open = rest
                .get(hashes..)
                .and_then(|s| s.strip_prefix('"'))
                .unwrap_or(rest);
            let close_suffix = format!("\"{}", "#".repeat(hashes));
            return after_open
                .strip_suffix(&close_suffix)
                .unwrap_or(after_open)
                .as_bytes()
                .to_vec();
        }
        let after_open = text.strip_prefix("b\"").unwrap_or(text);
        let body = after_open.strip_suffix('"').unwrap_or(after_open);
        let mut out = Vec::with_capacity(body.len());
        let mut chars = body.chars();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                continue;
            }
            match chars.next() {
                Some('n') => out.push(b'\n'),
                Some('r') => out.push(b'\r'),
                Some('t') => out.push(b'\t'),
                Some('0') => out.push(0),
                Some('\\') => out.push(b'\\'),
                Some('"') => out.push(b'"'),
                Some('\'') => out.push(b'\''),
                Some('x') => {
                    let h1 = chars.next();
                    let h2 = chars.next();
                    if let (Some(a), Some(b)) = (h1, h2) {
                        let hex = format!("{}{}", a, b);
                        if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                            out.push(byte);
                        } else {
                            out.extend_from_slice(b"\\x");
                            out.extend_from_slice(hex.as_bytes());
                        }
                    } else {
                        out.extend_from_slice(b"\\x");
                        if let Some(a) = h1 {
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(a.encode_utf8(&mut buf).as_bytes());
                        }
                    }
                }
                Some(other) => {
                    out.push(b'\\');
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
                }
                None => out.push(b'\\'),
            }
        }
        out
    }

    fn decode_char_or_byte_literal(text: &str) -> i128 {
        let after_open = text
            .strip_prefix("b'")
            .or_else(|| text.strip_prefix('\''))
            .unwrap_or(text);
        let inner = after_open.strip_suffix('\'').unwrap_or(after_open);
        match inner {
            "\\n" => '\n' as i128,
            "\\r" => '\r' as i128,
            "\\t" => '\t' as i128,
            "\\0" => 0,
            "\\\\" => '\\' as i128,
            "\\'" => '\'' as i128,
            "\\\"" => '"' as i128,
            _ if inner.starts_with("\\x") => u8::from_str_radix(&inner[2..], 16)
                .map(i128::from)
                .unwrap_or(0),
            _ if inner.starts_with("\\u{") && inner.ends_with('}') => {
                let hex = inner[3..inner.len() - 1].replace('_', "");
                u32::from_str_radix(&hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c as i128)
                    .unwrap_or(0)
            }
            _ => inner.chars().next().map(|c| c as i128).unwrap_or(0),
        }
    }

    fn lower_pattern_inner(&self, node: &SyntaxNode) -> ast::Pattern {
        let mut is_or = false;
        let mut is_variant_or_struct = false;
        let mut is_variant = false;
        let mut has_double_colon = false;

        for child in &node.children {
            match child {
                SyntaxElement::Token(tok)
                    if matches!(tok.kind, TokenKind::Bar | TokenKind::Pipe) =>
                {
                    is_or = true;
                }
                SyntaxElement::Token(tok) if tok.kind == TokenKind::OpenBrace => {
                    is_variant_or_struct = true;
                }
                SyntaxElement::Token(tok) if tok.kind == TokenKind::OpenParen => {
                    is_variant = true;
                }
                SyntaxElement::Token(tok) if tok.kind == TokenKind::DoubleColon => {
                    has_double_colon = true;
                }
                _ => {}
            }
        }

        if is_or {
            let mut alternatives = Vec::new();
            for child in &node.children {
                if let SyntaxElement::Node(n) = child {
                    if n.kind == NodeKind::Pattern {
                        match self.lower_pattern(n) {
                            ast::Pattern::Or(nested) => alternatives.extend(nested),
                            other => alternatives.push(other),
                        }
                    }
                }
            }
            return ast::Pattern::Or(alternatives);
        }

        let mut children_iter = node.children.iter().filter(|el| {
            !matches!(
                el,
                SyntaxElement::Token(t)
                    if matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
            )
        });

        if let Some(SyntaxElement::Token(t)) = children_iter.next() {
            match t.kind {
                TokenKind::Tilde => {
                    if let Some(SyntaxElement::Token(t2)) = children_iter.next() {
                        if self.is_naming_ident(t2.kind) && children_iter.next().is_none() {
                            let name = self.source[t2.span.lo.0 as usize..t2.span.hi.0 as usize]
                                .to_string();
                            return ast::Pattern::Ident(name, true, t2.span);
                        }
                    }
                    return ast::Pattern::Wildcard;
                }
                TokenKind::Int { .. }
                | TokenKind::Str { .. }
                | TokenKind::InterpolatedStr { .. }
                | TokenKind::ByteStr { .. }
                | TokenKind::Char { .. }
                | TokenKind::Byte { .. }
                | TokenKind::True
                | TokenKind::False
                | TokenKind::Nil => {
                    let text = &self.source[t.span.lo.0 as usize..t.span.hi.0 as usize];
                    let lit = if let TokenKind::Int { base, .. } = t.kind {
                        let clean = text.replace('_', "");
                        let val = match base {
                            izel_lexer::Base::Hexadecimal => i128::from_str_radix(
                                clean.trim_start_matches("0x").trim_start_matches("0X"),
                                16,
                            )
                            .unwrap_or(0),
                            izel_lexer::Base::Binary => i128::from_str_radix(
                                clean.trim_start_matches("0b").trim_start_matches("0B"),
                                2,
                            )
                            .unwrap_or(0),
                            izel_lexer::Base::Octal => i128::from_str_radix(
                                clean.trim_start_matches("0o").trim_start_matches("0O"),
                                8,
                            )
                            .unwrap_or(0),
                            izel_lexer::Base::Decimal => clean.parse::<i128>().unwrap_or(0),
                        };
                        ast::Literal::Int(val)
                    } else if matches!(
                        t.kind,
                        TokenKind::Str { .. } | TokenKind::InterpolatedStr { .. }
                    ) {
                        ast::Literal::Str(text.to_string())
                    } else if matches!(t.kind, TokenKind::ByteStr { .. }) {
                        ast::Literal::ByteStr(Self::decode_byte_str_literal(text))
                    } else if matches!(t.kind, TokenKind::Char { .. } | TokenKind::Byte { .. }) {
                        ast::Literal::Int(Self::decode_char_or_byte_literal(text))
                    } else if t.kind == TokenKind::True {
                        ast::Literal::Bool(true)
                    } else if t.kind == TokenKind::False {
                        ast::Literal::Bool(false)
                    } else {
                        ast::Literal::Nil
                    };
                    return ast::Pattern::Literal(lit);
                }
                TokenKind::OpenParen => {
                    let mut tuple_pats = Vec::new();
                    for child in children_iter {
                        if let SyntaxElement::Node(n) = child {
                            if n.kind == NodeKind::Pattern {
                                tuple_pats.push(self.lower_pattern(n));
                            }
                        }
                    }
                    return ast::Pattern::Tuple(tuple_pats);
                }
                TokenKind::OpenBracket => {
                    let mut slice_pats = Vec::new();
                    let mut is_rest = false;
                    for child in children_iter {
                        match child {
                            SyntaxElement::Token(tok) if tok.kind == TokenKind::DotDot => {
                                is_rest = true;
                            }
                            SyntaxElement::Token(tok)
                                if is_rest && self.is_naming_ident(tok.kind) =>
                            {
                                let rname = self.source
                                    [tok.span.lo.0 as usize..tok.span.hi.0 as usize]
                                    .to_string();
                                slice_pats.push(ast::Pattern::Rest(rname));
                                is_rest = false;
                            }
                            SyntaxElement::Node(n) if n.kind == NodeKind::Pattern => {
                                slice_pats.push(self.lower_pattern(n));
                            }
                            _ => {}
                        }
                    }
                    return ast::Pattern::Slice(slice_pats);
                }
                kind if self.is_naming_ident(kind) => {
                    let ident_span = t.span;
                    if !is_variant && !is_variant_or_struct && !has_double_colon {
                        let name = self.source[ident_span.lo.0 as usize..ident_span.hi.0 as usize]
                            .to_string();
                        if name == "_" {
                            return ast::Pattern::Wildcard;
                        }
                        return ast::Pattern::Ident(name, false, ident_span);
                    }
                }
                _ => {}
            }
        }

        if is_variant || (has_double_colon && !is_variant_or_struct) {
            let mut path_segments = Vec::new();
            let mut in_parens = false;
            let mut args = Vec::new();
            for child in &node.children {
                match child {
                    SyntaxElement::Token(t) if t.kind == TokenKind::OpenParen => {
                        in_parens = true;
                    }
                    SyntaxElement::Token(t) if !in_parens && self.is_naming_ident(t.kind) => {
                        path_segments.push(
                            self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                        );
                    }
                    SyntaxElement::Node(n) if n.kind == NodeKind::Pattern => {
                        args.push(self.lower_pattern(n));
                    }
                    _ => {}
                }
            }
            let variant_name = path_segments.join("::");
            return ast::Pattern::Variant(variant_name, args);
        }

        if is_variant_or_struct {
            let mut path_segments = Vec::new();
            let mut fields = Vec::new();
            let mut pending_field: Option<(String, Span)> = None;
            let mut in_braces = false;
            for child in &node.children {
                match child {
                    SyntaxElement::Token(t) if t.kind == TokenKind::OpenBrace => {
                        in_braces = true;
                    }
                    SyntaxElement::Token(t) if in_braces && t.kind == TokenKind::Comma => {
                        if let Some((fname, fspan)) = pending_field.take() {
                            if fname != "_" {
                                fields.push((
                                    fname.clone(),
                                    ast::Pattern::Ident(fname, false, fspan),
                                ));
                            }
                        }
                    }
                    SyntaxElement::Token(t) if t.kind == TokenKind::CloseBrace => {
                        if let Some((fname, fspan)) = pending_field.take() {
                            if fname != "_" {
                                fields.push((
                                    fname.clone(),
                                    ast::Pattern::Ident(fname, false, fspan),
                                ));
                            }
                        }
                        in_braces = false;
                    }
                    SyntaxElement::Token(t) if !in_braces && self.is_naming_ident(t.kind) => {
                        path_segments.push(
                            self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                        );
                    }
                    SyntaxElement::Token(t) if in_braces && self.is_naming_ident(t.kind) => {
                        if let Some((prev, pspan)) = pending_field.take() {
                            if prev != "_" {
                                fields
                                    .push((prev.clone(), ast::Pattern::Ident(prev, false, pspan)));
                            }
                        }
                        pending_field = Some((
                            self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                            t.span,
                        ));
                    }
                    SyntaxElement::Node(n) if in_braces && n.kind == NodeKind::Pattern => {
                        let pat = self.lower_pattern(n);
                        if let Some((fname, _)) = pending_field.take() {
                            fields.push((fname, pat));
                        } else if let ast::Pattern::Ident(ref name, true, _) = pat {
                            fields.push((name.clone(), pat));
                        }
                    }
                    _ => {}
                }
            }
            if let Some((fname, fspan)) = pending_field.take() {
                if fname != "_" {
                    fields.push((fname.clone(), ast::Pattern::Ident(fname, false, fspan)));
                }
            }
            let full_name = path_segments.join("::");
            return ast::Pattern::Struct {
                path: ast::Type::Prim(full_name),
                fields,
            };
        }

        ast::Pattern::Wildcard
    }

    fn collect_type_path_segments(
        &self,
        node: &SyntaxNode,
        path: &mut Vec<String>,
        generic_args: &mut Vec<ast::GenericArg>,
        trailing_args: &mut Vec<ast::GenericArg>,
    ) {
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if self.is_naming_ident(t.kind) => {
                    path.push(self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string());
                    trailing_args.clear();
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::GenericArgs => {
                    let ga = self.lower_generic_args(n);
                    trailing_args.extend(ga.iter().cloned());
                    generic_args.extend(ga);
                }
                SyntaxElement::Node(n) => {
                    self.collect_type_path_segments(n, path, generic_args, trailing_args);
                }
                _ => {}
            }
        }
    }

    fn lower_type_path(&self, node: &SyntaxNode) -> ast::Type {
        let mut path = Vec::new();
        let mut generic_args = Vec::new();
        let mut trailing_args = Vec::new();
        self.collect_type_path_segments(node, &mut path, &mut generic_args, &mut trailing_args);
        if path == ["std", "Witness"] && generic_args.len() == 1 && trailing_args.len() == 1 {
            return ast::Type::Witness(Box::new(trailing_args[0].clone()));
        }
        ast::Type::Path(path, generic_args)
    }

    fn lower_element_type(&self, element: &SyntaxElement) -> ast::Type {
        match element {
            SyntaxElement::Node(n) => self.lower_type(n),
            _ => ast::Type::Error,
        }
    }

    pub fn lower_expr(&self, node: &SyntaxNode) -> ast::Expr {
        let cur = self.depth.get();
        if cur >= MAX_LOWER_DEPTH {
            return ast::Expr::Literal(ast::Literal::Nil);
        }
        self.depth.set(cur + 1);
        let res = self.lower_expr_inner(node);
        self.depth.set(cur);
        res
    }

    fn lower_expr_inner(&self, node: &SyntaxNode) -> ast::Expr {
        match node.kind {
            NodeKind::Literal => {
                for child in &node.children {
                    if let SyntaxElement::Token(token) = child {
                        match &token.kind {
                            TokenKind::Int { base, .. } => {
                                let text = &self.source
                                    [token.span.lo.0 as usize..token.span.hi.0 as usize];
                                let clean = text.replace('_', "");
                                let val = match base {
                                    izel_lexer::Base::Hexadecimal => i128::from_str_radix(
                                        clean.trim_start_matches("0x").trim_start_matches("0X"),
                                        16,
                                    )
                                    .unwrap_or(0),
                                    izel_lexer::Base::Binary => i128::from_str_radix(
                                        clean.trim_start_matches("0b").trim_start_matches("0B"),
                                        2,
                                    )
                                    .unwrap_or(0),
                                    izel_lexer::Base::Octal => i128::from_str_radix(
                                        clean.trim_start_matches("0o").trim_start_matches("0O"),
                                        8,
                                    )
                                    .unwrap_or(0),
                                    izel_lexer::Base::Decimal => clean.parse::<i128>().unwrap_or(0),
                                };
                                return ast::Expr::Literal(ast::Literal::Int(val));
                            }
                            TokenKind::Float => {
                                let text = &self.source
                                    [token.span.lo.0 as usize..token.span.hi.0 as usize];
                                let val = text.replace('_', "").parse::<f64>().unwrap_or(0.0);
                                return ast::Expr::Literal(ast::Literal::Float(val));
                            }
                            TokenKind::Str { .. } | TokenKind::InterpolatedStr { .. } => {
                                let text = &self.source
                                    [token.span.lo.0 as usize..token.span.hi.0 as usize];
                                return ast::Expr::Literal(ast::Literal::Str(text.to_string()));
                            }
                            TokenKind::ByteStr { .. } => {
                                let text = &self.source
                                    [token.span.lo.0 as usize..token.span.hi.0 as usize];
                                return ast::Expr::Literal(ast::Literal::ByteStr(
                                    Self::decode_byte_str_literal(text),
                                ));
                            }
                            TokenKind::Char { .. } | TokenKind::Byte { .. } => {
                                let text = &self.source
                                    [token.span.lo.0 as usize..token.span.hi.0 as usize];
                                return ast::Expr::Literal(ast::Literal::Int(
                                    Self::decode_char_or_byte_literal(text),
                                ));
                            }
                            TokenKind::True => return ast::Expr::Literal(ast::Literal::Bool(true)),
                            TokenKind::False => {
                                return ast::Expr::Literal(ast::Literal::Bool(false))
                            }
                            TokenKind::Nil => return ast::Expr::Literal(ast::Literal::Nil),
                            _ => {}
                        }
                    }
                }
                ast::Expr::Literal(ast::Literal::Nil)
            }
            NodeKind::Ident => {
                for child in &node.children {
                    if let SyntaxElement::Token(token) = child {
                        if self.is_naming_ident(token.kind) || token.kind == TokenKind::SelfKw {
                            let text = &self.source
                                [token.span.lo.0 as usize..token.span.hi.0 as usize]
                                .to_string();
                            return ast::Expr::Ident(text.clone(), token.span);
                        }
                    }
                }
                ast::Expr::Literal(ast::Literal::Nil)
            }
            NodeKind::ParenExpr => {
                let mut expr = None;
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        expr = Some(self.lower_expr(n));
                        break;
                    }
                }
                expr.unwrap_or(ast::Expr::Literal(ast::Literal::Nil))
            }
            NodeKind::ArrayExpr => {
                let has_semicolon = node.children.iter().any(
                    |c| matches!(c, SyntaxElement::Token(t) if t.kind == TokenKind::Semicolon),
                );
                let has_error = node
                    .children
                    .iter()
                    .any(|c| matches!(c, SyntaxElement::Node(n) if n.kind == NodeKind::Error));
                let mut elems = Vec::new();
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        if n.kind != NodeKind::Error {
                            elems.push(self.lower_expr(n));
                        }
                    }
                }
                if has_semicolon {
                    if !has_error && elems.len() == 2 {
                        let mut it = elems.into_iter();
                        let val = it.next().unwrap();
                        let count = it.next().unwrap();
                        ast::Expr::ArrayRepeat(Box::new(val), Box::new(count))
                    } else {
                        ast::Expr::Literal(ast::Literal::Nil)
                    }
                } else {
                    ast::Expr::Array(elems)
                }
            }
            NodeKind::BinaryExpr => {
                let mut parts = Vec::new();
                for child in &node.children {
                    match child {
                        SyntaxElement::Node(_) => parts.push(child),
                        SyntaxElement::Token(t)
                            if !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment) =>
                        {
                            parts.push(child)
                        }
                        _ => {}
                    }
                }

                if parts.len() < 3 {
                    return ast::Expr::Literal(ast::Literal::Nil);
                }

                let lhs = self.lower_element(parts[0]);
                let op_tok = match parts[1] {
                    SyntaxElement::Token(t) => t,
                    _ => return ast::Expr::Literal(ast::Literal::Nil),
                };
                if op_tok.kind == TokenKind::As {
                    let ty = match parts[2] {
                        SyntaxElement::Node(n) => self.lower_type(n),
                        SyntaxElement::Token(t) => ast::Type::Prim(
                            self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                        ),
                    };
                    return ast::Expr::Cast(Box::new(lhs), ty);
                }

                let rhs = self.lower_element(parts[2]);

                match op_tok.kind {
                    TokenKind::Plus => {
                        ast::Expr::Binary(ast::BinaryOp::Add, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Minus => {
                        ast::Expr::Binary(ast::BinaryOp::Sub, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Star => {
                        ast::Expr::Binary(ast::BinaryOp::Mul, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Slash => {
                        ast::Expr::Binary(ast::BinaryOp::Div, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Percent => {
                        ast::Expr::Binary(ast::BinaryOp::Rem, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Ampersand => {
                        ast::Expr::Binary(ast::BinaryOp::BitAnd, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Bar => {
                        ast::Expr::Binary(ast::BinaryOp::BitOr, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Caret => {
                        ast::Expr::Binary(ast::BinaryOp::BitXor, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Shl => {
                        ast::Expr::Binary(ast::BinaryOp::Shl, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Shr => {
                        ast::Expr::Binary(ast::BinaryOp::Shr, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::EqEq | TokenKind::Is => {
                        ast::Expr::Binary(ast::BinaryOp::Eq, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::NotEq => {
                        ast::Expr::Binary(ast::BinaryOp::Ne, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Lt => {
                        ast::Expr::Binary(ast::BinaryOp::Lt, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Gt => {
                        ast::Expr::Binary(ast::BinaryOp::Gt, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Le => {
                        ast::Expr::Binary(ast::BinaryOp::Le, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Ge => {
                        ast::Expr::Binary(ast::BinaryOp::Ge, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::And => {
                        ast::Expr::Binary(ast::BinaryOp::And, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Or => {
                        ast::Expr::Binary(ast::BinaryOp::Or, Box::new(lhs), Box::new(rhs))
                    }
                    TokenKind::Pipe => self.desugar_pipeline(lhs, rhs),
                    TokenKind::QuestionQuestion => self.desugar_coalesce(lhs, rhs),
                    _ => ast::Expr::Literal(ast::Literal::Nil),
                }
            }
            NodeKind::CascadeExpr => {
                let mut expr = None;
                for child in &node.children {
                    if expr.is_none() {
                        if let SyntaxElement::Node(n) = child {
                            expr = Some(self.lower_expr(n));
                        }
                    }
                }
                let mut context = None;
                if node.children.len() > 3 {
                    let mut found_or = false;
                    for child in node.children.iter().skip(1) {
                        match child {
                            SyntaxElement::Token(t) if t.kind == TokenKind::Or => {
                                found_or = true;
                            }
                            SyntaxElement::Node(n) if found_or => {
                                context = Some(Box::new(self.lower_expr(n)));
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                ast::Expr::Cascade {
                    expr: Box::new(expr.unwrap_or(ast::Expr::Literal(ast::Literal::Nil))),
                    context,
                }
            }
            NodeKind::UnaryExpr => {
                let mut op = ast::UnaryOp::Neg;
                let mut is_tide = false;
                let mut expr = None;
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) => match t.kind {
                            TokenKind::Tide => is_tide = true,
                            TokenKind::Minus => op = ast::UnaryOp::Neg,
                            TokenKind::Not | TokenKind::Bang => op = ast::UnaryOp::Not,
                            TokenKind::Tilde => op = ast::UnaryOp::BitNot,
                            TokenKind::Star => op = ast::UnaryOp::Deref,
                            TokenKind::Ampersand => op = ast::UnaryOp::Ref(false),
                            TokenKind::AmpersandTilde => op = ast::UnaryOp::Ref(true),
                            _ => {}
                        },
                        SyntaxElement::Node(n) => expr = Some(self.lower_expr(n)),
                    }
                }
                let inner = Box::new(expr.unwrap_or(ast::Expr::Literal(ast::Literal::Nil)));
                if is_tide {
                    ast::Expr::Tide(inner)
                } else {
                    ast::Expr::Unary(op, inner)
                }
            }
            NodeKind::CallExpr => {
                let Some(target_node) = node.children.first() else {
                    return ast::Expr::Literal(ast::Literal::Nil);
                };
                let target = self.lower_element(target_node);
                let mut args = Vec::new();

                // Detect Witness::new() or Witness<P>::new()
                if let SyntaxElement::Node(n) = target_node {
                    if n.kind == NodeKind::MemberExpr {
                        if let Some(obj_node) = n.children.first() {
                            let mut member_name = String::new();
                            for child in &n.children {
                                if let SyntaxElement::Token(t) = child {
                                    if t.kind == TokenKind::Ident {
                                        member_name = self.source
                                            [t.span.lo.0 as usize..t.span.hi.0 as usize]
                                            .to_string();
                                    }
                                }
                            }

                            if member_name == "new" {
                                let obj_type = self.lower_element_type(obj_node);
                                if let ast::Type::Witness(arg) = obj_type {
                                    return ast::Expr::WitnessNew(arg);
                                }
                            }
                        }
                    }
                }

                for child in node.children.iter().skip(1) {
                    if let SyntaxElement::Node(n) = child {
                        if n.kind == NodeKind::Arg {
                            args.push(self.lower_arg(n));
                        } else if n.kind != NodeKind::GenericArgs {
                            // Some calls might still have direct Expr nodes if parser is inconsistent
                            args.push(ast::Arg {
                                label: None,
                                value: self.lower_expr(n),
                                span: n.span(),
                            });
                        }
                    }
                }
                ast::Expr::Call(Box::new(target), args)
            }
            NodeKind::IndexExpr => {
                let mut nodes = node.children.iter().filter_map(|c| match c {
                    SyntaxElement::Node(n) => Some(n),
                    _ => None,
                });
                let base = nodes
                    .next()
                    .map(|n| self.lower_expr(n))
                    .unwrap_or(ast::Expr::Literal(ast::Literal::Nil));
                let index = nodes
                    .next()
                    .map(|n| self.lower_expr(n))
                    .unwrap_or(ast::Expr::Literal(ast::Literal::Nil));
                ast::Expr::Index(Box::new(base), Box::new(index))
            }
            NodeKind::MemberExpr => {
                let Some(first_child) = node.children.first() else {
                    return ast::Expr::Literal(ast::Literal::Nil);
                };
                let target = self.lower_element(first_child);
                let mut name = String::new();
                let mut is_optional = false;
                for child in &node.children {
                    if let SyntaxElement::Token(t) = child {
                        if self.is_naming_ident(t.kind) {
                            name =
                                self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                        } else if t.kind == TokenKind::Question {
                            is_optional = true;
                        }
                    }
                }
                if is_optional {
                    return self.desugar_optional_chain(target, name, node.span());
                }
                ast::Expr::Member(Box::new(target), name, node.span())
            }
            NodeKind::PathExpr => {
                fn collect_path_idents(
                    node: &SyntaxNode,
                    lowerer: &Lowerer<'_>,
                    source: &str,
                    out: &mut Vec<String>,
                ) {
                    for child in &node.children {
                        match child {
                            SyntaxElement::Token(t) if lowerer.is_naming_ident(t.kind) => {
                                out.push(
                                    source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                                );
                            }
                            SyntaxElement::Node(n)
                                if n.kind == NodeKind::Ident
                                    || n.kind == NodeKind::PathExpr
                                    || n.kind == NodeKind::ZoneExpr =>
                            {
                                collect_path_idents(n, lowerer, source, out);
                            }
                            _ => {}
                        }
                    }
                }

                let mut path = Vec::new();
                let mut generic_args = Vec::new();
                collect_path_idents(node, self, self.source, &mut path);
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        if n.kind == NodeKind::GenericArgs {
                            generic_args = self.lower_generic_args(n);
                        }
                    }
                }
                ast::Expr::Path(path, generic_args)
            }
            NodeKind::GivenExpr => {
                let mut cond = None;
                let mut then_block = None;
                let mut else_expr = None;
                for child in &node.children {
                    match child {
                        SyntaxElement::Node(n)
                            if n.kind == NodeKind::Block && then_block.is_none() =>
                        {
                            then_block = Some(self.lower_block(n))
                        }
                        SyntaxElement::Node(n) if cond.is_none() => cond = Some(self.lower_expr(n)),
                        SyntaxElement::Node(n) => else_expr = Some(Box::new(self.lower_expr(n))),
                        _ => {}
                    }
                }
                ast::Expr::Given {
                    cond: Box::new(cond.unwrap_or(ast::Expr::Literal(ast::Literal::Nil))),
                    then_block: then_block.unwrap_or(ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: node.span(),
                    }),
                    else_expr,
                }
            }
            NodeKind::BreakExpr => ast::Expr::Break,
            NodeKind::NextExpr => ast::Expr::Next,
            NodeKind::LoopExpr => {
                let mut body = None;
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        if n.kind == NodeKind::Block {
                            body = Some(self.lower_block(n));
                            break;
                        }
                    }
                }
                ast::Expr::Loop(body.unwrap_or(ast::Block {
                    stmts: vec![],
                    expr: None,
                    span: node.span(),
                }))
            }
            NodeKind::WhileExpr => {
                let mut cond = None;
                let mut body = None;

                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        if n.kind == NodeKind::Block {
                            body = Some(self.lower_block(n));
                        } else if cond.is_none() {
                            cond = Some(self.lower_expr(n));
                        }
                    }
                }

                ast::Expr::While {
                    cond: Box::new(cond.unwrap_or(ast::Expr::Literal(ast::Literal::Nil))),
                    body: body.unwrap_or(ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: node.span(),
                    }),
                }
            }
            NodeKind::EachExpr => {
                let mut expr_nodes: Vec<&SyntaxNode> = Vec::new();
                let mut body = None;

                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        if n.kind == NodeKind::Block {
                            body = Some(self.lower_block(n));
                        } else {
                            expr_nodes.push(n);
                        }
                    }
                }

                let var_expr = expr_nodes.first().map(|n| self.lower_expr(n));
                let iter_expr = expr_nodes.get(1).map(|n| self.lower_expr(n));

                let var = match var_expr {
                    Some(ast::Expr::Ident(name, _)) => name,
                    _ => "_each_item".to_string(),
                };

                ast::Expr::Each {
                    var,
                    iter: Box::new(iter_expr.unwrap_or(ast::Expr::Literal(ast::Literal::Nil))),
                    body: body.unwrap_or(ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: node.span(),
                    }),
                }
            }
            NodeKind::Block => ast::Expr::Block(self.lower_block(node)),
            NodeKind::RawExpr => {
                let mut inner_node = None;
                for child in &node.children {
                    if let SyntaxElement::Node(n) = child {
                        inner_node = Some(n);
                        break;
                    }
                }
                if let Some(n) = inner_node {
                    ast::Expr::Raw(Box::new(self.lower_expr(n)))
                } else {
                    ast::Expr::Literal(ast::Literal::Nil)
                }
            }
            NodeKind::MacroCall => {
                let (macro_name, args) = self.lower_macro_call(node);
                if macro_name == "here" {
                    // Calculate line number dynamically based on the node's span.
                    let span = node.span();
                    let file_content = &self.source[..span.lo.0 as usize];
                    let line_number = file_content.chars().filter(|&c| c == '\n').count() + 1;

                    let location_string = format!("{}:{}", "main.iz", line_number);
                    ast::Expr::Literal(ast::Literal::Str(location_string))
                } else if macro_name == "asm" {
                    // Keep inline assembly as a first-class builtin call for later semantic checks.
                    let call_args = args
                        .into_iter()
                        .map(|value| ast::Arg {
                            label: None,
                            value,
                            span: node.span(),
                        })
                        .collect();
                    ast::Expr::Call(
                        Box::new(ast::Expr::Ident("asm".to_string(), node.span())),
                        call_args,
                    )
                } else if let Some(macro_decl) = self.macros.borrow().get(&macro_name).cloned() {
                    self.expand_macro_call(&macro_decl, &args)
                } else {
                    ast::Expr::Literal(ast::Literal::Nil)
                }
            }
            NodeKind::StructLiteral => {
                let Some(first_child) = node.children.first() else {
                    return ast::Expr::Literal(ast::Literal::Nil);
                };
                let path = self.lower_element_type(first_child);
                let mut fields = Vec::new();
                let mut current_field: Option<(String, Span)> = None;
                let mut state = 0; // 0: looking for field name, 1: looking for colon or shorthand comma/brace, 2: looking for expr

                for child in node.children.iter().skip(1) {
                    match child {
                        SyntaxElement::Node(n) => {
                            if state == 0 {
                                // Extract field name from node (skipping trivia)
                                for gc in &n.children {
                                    if let SyntaxElement::Token(t) = gc {
                                        if t.kind == TokenKind::Ident {
                                            current_field = Some((
                                                self.source
                                                    [t.span.lo.0 as usize..t.span.hi.0 as usize]
                                                    .to_string(),
                                                t.span,
                                            ));
                                            break;
                                        }
                                    }
                                }
                                state = 1;
                            } else if state == 2 {
                                if let Some((name, _)) = current_field.take() {
                                    fields.push((name, self.lower_expr(n)));
                                }
                                state = 0;
                            }
                        }
                        SyntaxElement::Token(t) => {
                            if t.kind == TokenKind::Colon {
                                state = 2;
                            } else if t.kind == TokenKind::Comma {
                                if state == 1 {
                                    if let Some((name, span)) = current_field.take() {
                                        fields.push((name.clone(), ast::Expr::Ident(name, span)));
                                    }
                                    state = 0;
                                }
                            } else if t.kind == TokenKind::CloseBrace {
                                break;
                            }
                        }
                    }
                }
                if let (1, Some((name, span))) = (state, current_field.take()) {
                    fields.push((name.clone(), ast::Expr::Ident(name, span)));
                }
                ast::Expr::StructLiteral { path, fields }
            }
            NodeKind::ZoneExpr => {
                let mut name = String::new();
                let mut body = None;
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) if t.kind == TokenKind::Ident => {
                            name =
                                self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                        }
                        SyntaxElement::Node(n) if n.kind == NodeKind::Block => {
                            body = Some(self.lower_block(n));
                        }
                        _ => {}
                    }
                }
                ast::Expr::Zone {
                    name,
                    body: body.unwrap_or(ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: node.span(),
                    }),
                }
            }
            NodeKind::SeekExpr => {
                let mut body = None;
                let mut catch_var = None;
                let mut catch_body = None;
                for child in &node.children {
                    match child {
                        SyntaxElement::Node(n) if n.kind == NodeKind::Block => {
                            if body.is_none() {
                                body = Some(self.lower_block(n));
                            } else {
                                catch_body = Some(self.lower_block(n));
                            }
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::Ident => {
                            catch_var = Some(
                                self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                            );
                        }
                        _ => {}
                    }
                }
                ast::Expr::Seek {
                    body: body.unwrap_or(ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: node.span(),
                    }),
                    catch_var,
                    catch_body,
                }
            }
            NodeKind::BindExpr => {
                let mut params = Vec::new();
                let mut body = None;
                let mut in_params = false;
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) if t.kind == TokenKind::Bar => {
                            in_params = !in_params;
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::Ident && in_params => {
                            params.push(
                                self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                            );
                        }
                        SyntaxElement::Node(n) if body.is_none() => {
                            body = Some(self.lower_expr(n));
                        }
                        _ => {}
                    }
                }
                ast::Expr::Bind {
                    params,
                    body: Box::new(body.unwrap_or(ast::Expr::Literal(ast::Literal::Nil))),
                }
            }
            NodeKind::BranchExpr => {
                let mut i = 0;
                let mut target = ast::Expr::Literal(ast::Literal::Nil);
                while i < node.children.len() {
                    if let SyntaxElement::Node(n) = &node.children[i] {
                        target = self.lower_expr(n);
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                let mut arms = Vec::new();

                while i < node.children.len() {
                    let mut pat = ast::Pattern::Wildcard;
                    let mut guard = None;
                    let mut body = ast::Expr::Literal(ast::Literal::Nil);

                    if let SyntaxElement::Node(n) = &node.children[i] {
                        if n.kind == NodeKind::Pattern {
                            pat = self.lower_pattern(n);
                            i += 1;
                        }
                    } else {
                        i += 1;
                        continue;
                    }

                    while i < node.children.len() {
                        match &node.children[i] {
                            SyntaxElement::Token(t) if t.kind == TokenKind::FatArrow => {
                                i += 1;
                                break;
                            }
                            SyntaxElement::Node(n) => {
                                guard = Some(self.lower_expr(n));
                                i += 1;
                            }
                            _ => i += 1,
                        }
                    }

                    while i < node.children.len() {
                        if let SyntaxElement::Token(t) = &node.children[i] {
                            if t.kind == TokenKind::Comma {
                                i += 1;
                                break;
                            }
                        }
                        if let SyntaxElement::Node(n) = &node.children[i] {
                            body = self.lower_expr(n);
                            i += 1;
                            break;
                        }
                        i += 1;
                    }

                    arms.push(ast::Arm {
                        pattern: pat,
                        guard,
                        body,
                        span: node.span(),
                    });
                }

                ast::Expr::Branch {
                    target: Box::new(target),
                    arms,
                }
            }
            _ => ast::Expr::Literal(ast::Literal::Nil),
        }
    }

    fn desugar_coalesce(&self, lhs: ast::Expr, rhs: ast::Expr) -> ast::Expr {
        // x ?? y -> branch x { Some(v) => v, None => y, Ok(v) => v, Err(_) => y }
        ast::Expr::Branch {
            target: Box::new(lhs),
            arms: vec![
                ast::Arm {
                    pattern: ast::Pattern::Variant(
                        "Some".to_string(),
                        vec![ast::Pattern::Ident("v".to_string(), false, Span::dummy())],
                    ),
                    guard: None,
                    body: ast::Expr::Ident("v".to_string(), Span::dummy()),
                    span: Span::dummy(),
                },
                ast::Arm {
                    pattern: ast::Pattern::Variant("None".to_string(), vec![]),
                    guard: None,
                    body: rhs.clone(),
                    span: Span::dummy(),
                },
                ast::Arm {
                    pattern: ast::Pattern::Variant(
                        "Ok".to_string(),
                        vec![ast::Pattern::Ident("v".to_string(), false, Span::dummy())],
                    ),
                    guard: None,
                    body: ast::Expr::Ident("v".to_string(), Span::dummy()),
                    span: Span::dummy(),
                },
                ast::Arm {
                    pattern: ast::Pattern::Wildcard,
                    guard: None,
                    body: rhs,
                    span: Span::dummy(),
                },
            ],
        }
    }

    fn desugar_optional_chain(&self, target: ast::Expr, name: String, span: Span) -> ast::Expr {
        // x?.y -> branch x { Some(t) => Some(t.y), _ => nil }
        ast::Expr::Branch {
            target: Box::new(target),
            arms: vec![
                ast::Arm {
                    pattern: ast::Pattern::Variant(
                        "Some".to_string(),
                        vec![ast::Pattern::Ident("t".to_string(), false, Span::dummy())],
                    ),
                    guard: None,
                    body: ast::Expr::Call(
                        Box::new(ast::Expr::Ident("Some".to_string(), Span::dummy())),
                        vec![ast::Arg {
                            label: None,
                            value: ast::Expr::Member(
                                Box::new(ast::Expr::Ident("t".to_string(), Span::dummy())),
                                name,
                                span,
                            ),
                            span,
                        }],
                    ),
                    span,
                },
                ast::Arm {
                    pattern: ast::Pattern::Wildcard,
                    guard: None,
                    body: ast::Expr::Literal(ast::Literal::Nil),
                    span,
                },
            ],
        }
    }

    fn lower_generic_args(&self, node: &SyntaxNode) -> Vec<ast::GenericArg> {
        let mut args = Vec::new();
        for child in &node.children {
            if let SyntaxElement::Node(n) = child {
                if n.kind == NodeKind::GenericArg {
                    for gc in &n.children {
                        if let SyntaxElement::Node(arg_node) = gc {
                            if matches!(
                                arg_node.kind,
                                NodeKind::Ident
                                    | NodeKind::PathExpr
                                    | NodeKind::Type
                                    | NodeKind::PointerType
                                    | NodeKind::OptionalType
                                    | NodeKind::SliceType
                            ) {
                                args.push(ast::GenericArg::Type(self.lower_type(arg_node)));
                            } else {
                                args.push(ast::GenericArg::Expr(self.lower_expr(arg_node)));
                            }
                        }
                    }
                }
            }
        }
        args
    }

    fn lower_element(&self, element: &SyntaxElement) -> ast::Expr {
        match element {
            SyntaxElement::Node(node) => self.lower_expr(node),
            _ => ast::Expr::Literal(ast::Literal::Nil),
        }
    }

    // Item-specific lowerers
    fn lower_scroll(&self, node: &SyntaxNode) -> ast::Scroll {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut variants = Vec::new();
        let mut attributes = Vec::new();
        for child in &node.children {
            match child {
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::Ident => {
                    name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Variant => {
                    variants.push(self.lower_variant(n));
                }
                _ => {}
            }
        }
        ast::Scroll {
            name,
            visibility,
            variants,
            attributes,
            span: node.span(),
        }
    }

    fn lower_variant(&self, node: &SyntaxNode) -> ast::Variant {
        let mut name = String::new();
        let mut fields: Option<Vec<ast::Field>> = None;
        let mut tuple_idx = 0usize;
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::Ident && name.is_empty() => {
                    name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Field => {
                    let f = self.lower_field(n);
                    fields.get_or_insert_with(Vec::new).push(f);
                }
                SyntaxElement::Node(n) => {
                    let ty = self.lower_type(n);
                    let f = ast::Field {
                        name: tuple_idx.to_string(),
                        ty,
                        visibility: ast::Visibility::Open,
                        span: n.span(),
                    };
                    tuple_idx += 1;
                    fields.get_or_insert_with(Vec::new).push(f);
                }
                _ => {}
            }
        }
        ast::Variant {
            name,
            fields,
            span: node.span(),
        }
    }

    fn lower_alias(&self, node: &SyntaxNode) -> ast::Alias {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut ty = ast::Type::Error;
        let mut attributes = Vec::new();

        for child in &node.children {
            match child {
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::Ident => {
                    name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n)
                    if matches!(
                        n.kind,
                        NodeKind::Type
                            | NodeKind::PointerType
                            | NodeKind::OptionalType
                            | NodeKind::SliceType
                            | NodeKind::Ident
                            | NodeKind::PathExpr
                    ) =>
                {
                    ty = self.lower_type(n);
                }
                _ => {}
            }
        }

        ast::Alias {
            name,
            visibility,
            ty,
            attributes,
            span: node.span(),
        }
    }
    fn lower_weave(&self, node: &SyntaxNode) -> ast::Weave {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut parents = Vec::new();
        let mut associated_types = Vec::new();
        let mut methods = Vec::new();
        let mut attributes = Vec::new();

        let mut in_body = false;
        let mut found_colon = false;
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::Colon => {
                    found_colon = true;
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::OpenBrace => {
                    in_body = true;
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(t)
                    if t.kind == TokenKind::Ident && !in_body && name.is_empty() =>
                {
                    name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n)
                    if (n.kind == NodeKind::Type
                        || n.kind == NodeKind::Ident
                        || n.kind == NodeKind::PathExpr
                        || n.kind == NodeKind::PointerType
                        || n.kind == NodeKind::OptionalType)
                        && !in_body =>
                {
                    let ty = self.lower_type(n);
                    if name.is_empty() {
                        if let ast::Type::Prim(s) = &ty {
                            name = s.clone();
                        }
                    } else if found_colon {
                        parents.push(ty);
                    }
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::TypeAlias => {
                    let alias = self.lower_alias(n);
                    associated_types.push(alias.name);
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::ForgeDecl => {
                    methods.push(self.lower_forge(n));
                }
                _ => {}
            }
        }

        ast::Weave {
            name,
            visibility,
            parents,
            associated_types,
            methods,
            attributes,
            span: node.span(),
        }
    }

    fn lower_ward(&self, node: &SyntaxNode) -> ast::Ward {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut items = Vec::new();
        let mut attributes = Vec::new();
        for child in &node.children {
            match child {
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::Ident => {
                    name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n) => {
                    items.extend(self.lower_item(n));
                }
                _ => {}
            }
        }
        ast::Ward {
            name,
            visibility,
            items,
            attributes,
            span: node.span(),
        }
    }

    fn lower_draw(&self, node: &SyntaxNode) -> ast::Draw {
        let mut path = Vec::new();
        let mut is_wildcard = false;
        for child in &node.children {
            if let SyntaxElement::Token(t) = child {
                if t.kind == TokenKind::Ident {
                    path.push(self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string());
                } else if t.kind == TokenKind::Star {
                    is_wildcard = true;
                }
            }
        }
        ast::Draw {
            path,
            is_wildcard,
            span: node.span(),
        }
    }

    fn lower_impl(&self, node: &SyntaxNode) -> ast::Impl {
        let mut target = ast::Type::Error;
        let mut weave = None;
        let mut items = Vec::new();
        let mut attributes = Vec::new();

        let mut found_for = false;
        let mut types_found = 0;
        for child in &node.children {
            match child {
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::For => {
                    found_for = true;
                }
                SyntaxElement::Node(n)
                    if n.kind == NodeKind::ForgeDecl || n.kind == NodeKind::TypeAlias =>
                {
                    items.extend(self.lower_item(n));
                }
                SyntaxElement::Node(n)
                    if n.kind == NodeKind::Type
                        || n.kind == NodeKind::Ident
                        || n.kind == NodeKind::PathExpr
                        || n.kind == NodeKind::SliceType
                        || n.kind == NodeKind::PointerType
                        || n.kind == NodeKind::OptionalType =>
                {
                    let ty = self.lower_type(n);
                    if types_found == 0 {
                        weave = Some(ty);
                    } else {
                        target = ty;
                    }
                    types_found += 1;
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::Ident => {
                    let ty = ast::Type::Prim(
                        self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string(),
                    );
                    if types_found == 0 {
                        weave = Some(ty);
                    } else {
                        target = ty;
                    }
                    types_found += 1;
                }
                _ => {}
            }
        }

        if !found_for && weave.is_some() {
            target = weave.take().unwrap();
        }

        ast::Impl {
            target,
            weave,
            items,
            attributes,
            span: node.span(),
        }
    }

    fn lower_effect(&self, node: &SyntaxNode) -> String {
        for child in &node.children {
            if let SyntaxElement::Token(t) = child {
                if matches!(t.kind, TokenKind::Ident | TokenKind::Pure) {
                    return self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
            }
        }
        String::new()
    }

    fn is_naming_ident(&self, kind: TokenKind) -> bool {
        kind.is_naming_ident()
    }

    fn lower_attributes(&self, node: &SyntaxNode) -> Vec<ast::Attribute> {
        let mut attrs = Vec::new();
        for child in &node.children {
            if let SyntaxElement::Node(n) = child {
                if n.kind == NodeKind::Attribute {
                    attrs.push(self.lower_attribute(n));
                }
            }
        }
        attrs
    }

    fn lower_attribute(&self, node: &SyntaxNode) -> ast::Attribute {
        let mut name = String::new();
        let mut args = Vec::new();
        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::Ident => {
                    name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n)
                    if n.kind != NodeKind::Attributes && n.kind != NodeKind::Attribute =>
                {
                    args.push(self.lower_expr(n));
                }
                _ => {}
            }
        }
        ast::Attribute {
            name,
            args,
            span: node.span(),
        }
    }

    fn desugar_pipeline(&self, lhs: ast::Expr, rhs: ast::Expr) -> ast::Expr {
        // x |> f     => f(x)
        // x |> f(y)  => f(x, y)
        let span = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(0),
            izel_span::SourceId(0),
        );
        let lhs_arg = ast::Arg {
            label: None,
            value: lhs,
            span,
        };

        match rhs {
            ast::Expr::Call(callee, mut args) => {
                // Prepend lhs to args
                args.insert(0, lhs_arg);
                ast::Expr::Call(callee, args)
            }
            // If it's just an identifier or member access, treat it as a call with no args except lhs
            ast::Expr::Ident(..) | ast::Expr::Path(..) | ast::Expr::Member(..) => {
                ast::Expr::Call(Box::new(rhs), vec![lhs_arg])
            }
            _ => {
                // Fallback: This shouldn't happen in valid Izel, but we wrap it in a call just in case
                ast::Expr::Call(Box::new(rhs), vec![lhs_arg])
            }
        }
    }

    fn lower_macro_call(&self, node: &SyntaxNode) -> (String, Vec<ast::Expr>) {
        let mut macro_name = String::new();
        let mut args = Vec::new();

        for child in &node.children {
            match child {
                SyntaxElement::Token(t) if t.kind == TokenKind::Ident && macro_name.is_empty() => {
                    macro_name =
                        self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n) if n.kind == NodeKind::Arg => {
                    for gc in &n.children {
                        if let SyntaxElement::Node(expr_node) = gc {
                            args.push(self.lower_expr(expr_node));
                            break;
                        }
                    }
                }
                _ => {}
            }
        }

        (macro_name, args)
    }

    fn expand_macro_call(&self, macro_decl: &ast::MacroDecl, args: &[ast::Expr]) -> ast::Expr {
        if macro_decl.params.iter().any(|p| p.is_variadic) {
            return ast::Expr::Literal(ast::Literal::Nil);
        }

        if macro_decl.params.len() != args.len() {
            return ast::Expr::Literal(ast::Literal::Nil);
        }

        let mut subst = HashMap::new();
        for (param, arg) in macro_decl.params.iter().zip(args.iter()) {
            subst.insert(param.name.clone(), arg.clone());
        }

        ast::Expr::Block(self.substitute_block(&macro_decl.body, &subst))
    }

    fn substitute_block(
        &self,
        block: &ast::Block,
        subst: &HashMap<String, ast::Expr>,
    ) -> ast::Block {
        ast::Block {
            stmts: block
                .stmts
                .iter()
                .map(|stmt| self.substitute_stmt(stmt, subst))
                .collect(),
            expr: block
                .expr
                .as_ref()
                .map(|expr| Box::new(self.substitute_expr(expr, subst))),
            span: block.span,
        }
    }

    fn substitute_stmt(&self, stmt: &ast::Stmt, subst: &HashMap<String, ast::Expr>) -> ast::Stmt {
        match stmt {
            ast::Stmt::Expr(expr) => ast::Stmt::Expr(self.substitute_expr(expr, subst)),
            ast::Stmt::Let {
                pat,
                ty,
                init,
                span,
            } => ast::Stmt::Let {
                pat: pat.clone(),
                ty: ty.clone(),
                init: init.as_ref().map(|expr| self.substitute_expr(expr, subst)),
                span: *span,
            },
            ast::Stmt::Assign { target, expr, span } => ast::Stmt::Assign {
                target: self.substitute_expr(target, subst),
                expr: self.substitute_expr(expr, subst),
                span: *span,
            },
        }
    }

    fn substitute_expr(&self, expr: &ast::Expr, subst: &HashMap<String, ast::Expr>) -> ast::Expr {
        let cur = self.depth.get();
        if cur >= MAX_LOWER_DEPTH {
            return expr.clone();
        }
        self.depth.set(cur + 1);
        let res = self.substitute_expr_inner(expr, subst);
        self.depth.set(cur);
        res
    }

    fn substitute_expr_inner(
        &self,
        expr: &ast::Expr,
        subst: &HashMap<String, ast::Expr>,
    ) -> ast::Expr {
        match expr {
            ast::Expr::Ident(name, _) => subst.get(name).cloned().unwrap_or_else(|| expr.clone()),
            ast::Expr::Binary(op, lhs, rhs) => ast::Expr::Binary(
                op.clone(),
                Box::new(self.substitute_expr(lhs, subst)),
                Box::new(self.substitute_expr(rhs, subst)),
            ),
            ast::Expr::Unary(op, inner) => {
                ast::Expr::Unary(op.clone(), Box::new(self.substitute_expr(inner, subst)))
            }
            ast::Expr::Call(callee, args) => ast::Expr::Call(
                Box::new(self.substitute_expr(callee, subst)),
                args.iter()
                    .map(|arg| ast::Arg {
                        label: arg.label.clone(),
                        value: self.substitute_expr(&arg.value, subst),
                        span: arg.span,
                    })
                    .collect(),
            ),
            ast::Expr::Member(base, name, span) => ast::Expr::Member(
                Box::new(self.substitute_expr(base, subst)),
                name.clone(),
                *span,
            ),
            ast::Expr::Index(base, index) => ast::Expr::Index(
                Box::new(self.substitute_expr(base, subst)),
                Box::new(self.substitute_expr(index, subst)),
            ),
            ast::Expr::Block(block) => ast::Expr::Block(self.substitute_block(block, subst)),
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => ast::Expr::Given {
                cond: Box::new(self.substitute_expr(cond, subst)),
                then_block: self.substitute_block(then_block, subst),
                else_expr: else_expr
                    .as_ref()
                    .map(|expr| Box::new(self.substitute_expr(expr, subst))),
            },
            ast::Expr::Loop(body) => ast::Expr::Loop(self.substitute_block(body, subst)),
            ast::Expr::While { cond, body } => ast::Expr::While {
                cond: Box::new(self.substitute_expr(cond, subst)),
                body: self.substitute_block(body, subst),
            },
            ast::Expr::Zone { name, body } => ast::Expr::Zone {
                name: name.clone(),
                body: self.substitute_block(body, subst),
            },
            ast::Expr::Each { var, iter, body } => ast::Expr::Each {
                var: var.clone(),
                iter: Box::new(self.substitute_expr(iter, subst)),
                body: self.substitute_block(body, subst),
            },
            ast::Expr::Bind { params, body } => ast::Expr::Bind {
                params: params.clone(),
                body: Box::new(self.substitute_expr(body, subst)),
            },
            ast::Expr::Branch { target, arms } => ast::Expr::Branch {
                target: Box::new(self.substitute_expr(target, subst)),
                arms: arms
                    .iter()
                    .map(|arm| ast::Arm {
                        pattern: arm.pattern.clone(),
                        guard: arm.guard.as_ref().map(|g| self.substitute_expr(g, subst)),
                        body: self.substitute_expr(&arm.body, subst),
                        span: arm.span,
                    })
                    .collect(),
            },
            ast::Expr::Seek {
                body,
                catch_var,
                catch_body,
            } => ast::Expr::Seek {
                body: self.substitute_block(body, subst),
                catch_var: catch_var.clone(),
                catch_body: catch_body
                    .as_ref()
                    .map(|block| self.substitute_block(block, subst)),
            },
            ast::Expr::Raw(inner) => ast::Expr::Raw(Box::new(self.substitute_expr(inner, subst))),
            ast::Expr::Return(inner) => {
                ast::Expr::Return(Box::new(self.substitute_expr(inner, subst)))
            }
            ast::Expr::StructLiteral { path, fields } => ast::Expr::StructLiteral {
                path: path.clone(),
                fields: fields
                    .iter()
                    .map(|(name, value)| (name.clone(), self.substitute_expr(value, subst)))
                    .collect(),
            },
            ast::Expr::Cascade { expr, context } => ast::Expr::Cascade {
                expr: Box::new(self.substitute_expr(expr, subst)),
                context: context
                    .as_ref()
                    .map(|ctx| Box::new(self.substitute_expr(ctx, subst))),
            },
            ast::Expr::Tide(inner) => ast::Expr::Tide(Box::new(self.substitute_expr(inner, subst))),
            ast::Expr::Cast(inner, ty) => {
                ast::Expr::Cast(Box::new(self.substitute_expr(inner, subst)), ty.clone())
            }
            _ => expr.clone(),
        }
    }

    fn lower_static(&self, node: &SyntaxNode) -> ast::Static {
        let visibility = self.lower_visibility(node);
        let mut name = String::new();
        let mut ty = ast::Type::Prim("()".to_string());
        let mut value = None;
        let mut is_mut = false;
        let mut attributes = Vec::new();
        let mut expect_type = false;
        let mut expect_value = false;

        for child in &node.children {
            match child {
                SyntaxElement::Node(n) if n.kind == NodeKind::Attributes => {
                    attributes = self.lower_attributes(n);
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::Colon => {
                    expect_type = true;
                    expect_value = false;
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::Equal => {
                    expect_value = true;
                    expect_type = false;
                }
                SyntaxElement::Token(t) if t.kind == TokenKind::Tilde => {
                    is_mut = true;
                }
                SyntaxElement::Token(t) if self.is_naming_ident(t.kind) => {
                    name = self.source[t.span.lo.0 as usize..t.span.hi.0 as usize].to_string();
                }
                SyntaxElement::Node(n) if expect_type => {
                    ty = self.lower_type(n);
                    expect_type = false;
                }
                SyntaxElement::Node(n) if expect_value => {
                    value = Some(self.lower_expr(n));
                    expect_value = false;
                }
                _ => {}
            }
        }

        ast::Static {
            name,
            visibility,
            ty,
            value,
            is_mut,
            attributes,
            span: node.span(),
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_lexer::{Lexer, Token, TokenKind};
    use izel_parser::Parser;
    use izel_span::{BytePos, SourceId, Span};

    fn tokenize(source: &str) -> Vec<Token> {
        let mut lexer = Lexer::new(source, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let token = lexer.next_token();
            if token.kind == TokenKind::Eof {
                tokens.push(token);
                break;
            }
            tokens.push(token);
        }
        tokens
    }

    fn parse_decl_node(source: &str) -> SyntaxNode {
        let tokens = tokenize(source);
        let mut parser = Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        parser.parse_decl()
    }

    fn parse_type_node(source: &str) -> SyntaxNode {
        let tokens = tokenize(source);
        let mut parser = Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        parser.parse_type()
    }

    fn parse_pattern_node(source: &str) -> SyntaxNode {
        let tokens = tokenize(source);
        let mut parser = Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        parser.parse_pattern()
    }

    fn parse_expr_node(source: &str) -> SyntaxNode {
        let tokens = tokenize(source);
        let mut parser = Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        parser.parse_expr(izel_parser::expr::Precedence::None)
    }

    fn mk_span(lo: u32, hi: u32) -> Span {
        Span::new(BytePos(lo), BytePos(hi), SourceId(0))
    }

    fn mk_token(kind: TokenKind, lo: u32, hi: u32) -> Token {
        Token::new(kind, mk_span(lo, hi))
    }

    fn into_forge_item(item: ast::Item) -> ast::Forge {
        match item {
            ast::Item::Forge(f) => f,
            other => panic!("expected forge item, got {other:?}"),
        }
    }

    fn into_dual_item(item: ast::Item) -> ast::Dual {
        match item {
            ast::Item::Dual(d) => d,
            other => panic!("expected dual item, got {other:?}"),
        }
    }

    fn into_macro_item(item: ast::Item) -> ast::MacroDecl {
        match item {
            ast::Item::Macro(m) => m,
            other => panic!("expected macro item, got {other:?}"),
        }
    }

    fn into_bridge_item(item: ast::Item) -> ast::Bridge {
        match item {
            ast::Item::Bridge(b) => b,
            other => panic!("expected bridge item, got {other:?}"),
        }
    }

    fn as_forge_item(item: &ast::Item) -> &ast::Forge {
        match item {
            ast::Item::Forge(f) => f,
            other => panic!("expected forge item, got {other:?}"),
        }
    }

    fn as_dual_item(item: &ast::Item) -> &ast::Dual {
        match item {
            ast::Item::Dual(d) => d,
            other => panic!("expected dual item, got {other:?}"),
        }
    }

    fn as_weave_item(item: &ast::Item) -> &ast::Weave {
        match item {
            ast::Item::Weave(w) => w,
            other => panic!("expected weave item, got {other:?}"),
        }
    }

    fn as_ward_item(item: &ast::Item) -> &ast::Ward {
        match item {
            ast::Item::Ward(w) => w,
            other => panic!("expected ward item, got {other:?}"),
        }
    }

    fn as_impl_item(item: &ast::Item) -> &ast::Impl {
        match item {
            ast::Item::Impl(i) => i,
            other => panic!("expected impl item, got {other:?}"),
        }
    }

    fn as_static_item(item: &ast::Item) -> &ast::Static {
        match item {
            ast::Item::Static(s) => s,
            other => panic!("expected static item, got {other:?}"),
        }
    }

    fn as_echo_item(item: &ast::Item) -> &ast::Echo {
        match item {
            ast::Item::Echo(e) => e,
            other => panic!("expected echo item, got {other:?}"),
        }
    }

    fn let_stmt_init(stmt: &ast::Stmt) -> &ast::Expr {
        match stmt {
            ast::Stmt::Let {
                init: Some(init), ..
            } => init,
            other => panic!("expected let statement with initializer, got {other:?}"),
        }
    }

    fn as_block_expr(expr: &ast::Expr) -> &ast::Block {
        match expr {
            ast::Expr::Block(block) => block,
            other => panic!("expected block expression, got {other:?}"),
        }
    }

    fn binary_add_parts(expr: Option<&ast::Expr>) -> (&ast::Expr, &ast::Expr) {
        match expr {
            Some(ast::Expr::Binary(ast::BinaryOp::Add, lhs, rhs)) => (lhs.as_ref(), rhs.as_ref()),
            other => panic!("expected binary add expression, got {other:?}"),
        }
    }

    #[test]
    fn test_lower_attributes() {
        let source = "@proof forge f() {}";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();

        let lowerer = Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let item = items.pop().unwrap();

        assert!(matches!(
            item,
            ast::Item::Forge(ast::Forge {
                ref name,
                ref attributes,
                ..
            }) if name == "f" && attributes.len() == 1 && attributes[0].name == "proof"
        ));
    }

    #[test]
    fn test_extractor_helpers_panic_on_mismatch() {
        let wrong_item = ast::Item::Draw(ast::Draw {
            path: vec![],
            is_wildcard: false,
            span: Span::dummy(),
        });

        assert!(std::panic::catch_unwind(|| into_forge_item(wrong_item.clone())).is_err());
        assert!(std::panic::catch_unwind(|| into_dual_item(wrong_item.clone())).is_err());
        assert!(std::panic::catch_unwind(|| into_macro_item(wrong_item.clone())).is_err());
        assert!(std::panic::catch_unwind(|| into_bridge_item(wrong_item.clone())).is_err());
        assert!(std::panic::catch_unwind(|| as_forge_item(&wrong_item)).is_err());
        assert!(std::panic::catch_unwind(|| as_dual_item(&wrong_item)).is_err());
        assert!(std::panic::catch_unwind(|| as_weave_item(&wrong_item)).is_err());
        assert!(std::panic::catch_unwind(|| as_ward_item(&wrong_item)).is_err());
        assert!(std::panic::catch_unwind(|| as_impl_item(&wrong_item)).is_err());
        assert!(std::panic::catch_unwind(|| as_static_item(&wrong_item)).is_err());
        assert!(std::panic::catch_unwind(|| as_echo_item(&wrong_item)).is_err());

        let wrong_stmt = ast::Stmt::Expr(ast::Expr::Literal(ast::Literal::Nil));
        assert!(std::panic::catch_unwind(|| let_stmt_init(&wrong_stmt)).is_err());

        let wrong_expr = ast::Expr::Literal(ast::Literal::Nil);
        assert!(std::panic::catch_unwind(|| as_block_expr(&wrong_expr)).is_err());
        assert!(std::panic::catch_unwind(|| binary_add_parts(None)).is_err());
    }

    #[test]
    fn test_lower_attributes_with_args() {
        let source = "@requires(n > 0) forge f(n: i32) {}";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();

        let lowerer = Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let item = items.pop().unwrap();

        assert!(matches!(
            item,
            ast::Item::Forge(ast::Forge {
                ref name,
                ref attributes,
                ..
            }) if name == "f"
                && attributes.len() == 1
                && attributes[0].name == "requires"
                && attributes[0].args.len() == 1
        ));
    }

    #[test]
    fn test_lower_cascade_expr() {
        let source = "foo!";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_expr(izel_parser::expr::Precedence::None);

        let lowerer = Lowerer::new(source);
        let expr = lowerer.lower_expr(&cst);

        assert!(matches!(
            expr,
            ast::Expr::Cascade {
                expr,
                context: None
            } if matches!(*expr, ast::Expr::Ident(..))
        ));
    }

    #[test]
    fn test_lower_macro_here() {
        let source = "here!()";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_expr(izel_parser::expr::Precedence::None);

        let lowerer = Lowerer::new(source);
        let expr = lowerer.lower_expr(&cst);

        assert!(matches!(
            expr,
            ast::Expr::Literal(ast::Literal::Str(ref s)) if s == "main.iz:1"
        ));
    }

    #[test]
    fn test_lower_dual_decl() {
        let source = "dual shape JsonFormat<T> { forge encode(&self, val: &T) }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();

        let lowerer = Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let item = items.remove(0); // Take the first item which should be Dual

        let d = into_dual_item(item);
        assert_eq!(d.name, "JsonFormat");
        assert_eq!(d.generic_params.len(), 1);
        // Elaboration should have generated the inverse decode method, resulting in 3 items!
        assert_eq!(d.items.len(), 3);

        let mut found_encode = false;
        let mut found_decode = false;
        for i in d.items {
            if let ast::Item::Forge(f) = i {
                if f.name == "encode" {
                    found_encode = true;
                }
                if f.name == "decode" {
                    found_decode = true;
                }
            }
        }
        assert!(
            found_encode && found_decode,
            "Both encode and decode should be present"
        );
    }

    #[test]
    fn test_lower_dual_shape_with_fields() {
        let source = "dual shape Point { x: i32, y: i32 }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();

        let lowerer = Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let item = items.remove(0);

        let d = into_dual_item(item);
        assert_eq!(d.name, "Point");
        // Should contain: Shape, encode, decode (3 items total)
        assert_eq!(d.items.len(), 3);

        let mut has_shape = false;
        let mut has_encode = false;
        let mut has_decode = false;

        for inner in &d.items {
            if let ast::Item::Shape(s) = inner {
                assert_eq!(s.name, "Point");
                assert_eq!(s.fields.len(), 2);
                has_shape = true;
            }
            if let ast::Item::Forge(f) = inner {
                if f.name == "encode" {
                    has_encode = true;
                }
                if f.name == "decode" {
                    has_decode = true;
                }
            }
        }
        assert!(has_shape && has_encode && has_decode);
    }

    #[test]
    fn test_lower_dual_decl_generates_missing_encode_from_decode() {
        let source =
            "dual shape JsonFormat<T> { forge decode(&self, raw: JsonValue) -> T { raw } }";

        let source_id = SourceId(0);
        let mut lexer = Lexer::new(source, source_id);
        let mut tokens = Vec::new();

        loop {
            let t = lexer.next_token();
            if t.kind == TokenKind::Eof {
                tokens.push(t);
                break;
            }
            tokens.push(t);
        }

        let mut parser = Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = Lowerer::new(source);
        let items = lowerer.lower_item(&cst);

        let d = as_dual_item(&items[0]);
        let mut found_encode = false;
        let mut found_decode = false;

        for it in &d.items {
            if let ast::Item::Forge(f) = it {
                if f.name == "encode" {
                    found_encode = true;
                }
                if f.name == "decode" {
                    found_decode = true;
                }
            }
        }

        assert!(
            found_encode && found_decode,
            "Both encode and decode should be present after elaboration"
        );
    }

    #[test]
    fn test_lower_dual_effectful_generates_roundtrip_test_item() {
        let source = "dual shape JsonFormat<T> { forge encode(&self, val: &T) !io { val } forge decode(&self, raw: JsonValue) !net { raw } forge helper(&self, val: &T) { val } }";

        let source_id = SourceId(0);
        let mut lexer = Lexer::new(source, source_id);
        let mut tokens = Vec::new();

        loop {
            let t = lexer.next_token();
            if t.kind == TokenKind::Eof {
                tokens.push(t);
                break;
            }
            tokens.push(t);
        }

        let mut parser = Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let helper_decl = parse_decl_node("forge helper() { give }");
        items.extend(lowerer.lower_item(&helper_decl));

        assert!(items.len() >= 2);

        let mut expected_effects = Vec::new();
        for item in &items {
            if let ast::Item::Dual(d) = item {
                for f in d
                    .items
                    .iter()
                    .filter_map(|inner| {
                        if let ast::Item::Forge(f) = inner {
                            return Some(f);
                        }
                        None
                    })
                    .filter(|f| matches!(f.name.as_str(), "encode" | "decode"))
                {
                    expected_effects.extend(f.effects.iter().cloned());
                }
            }
        }

        expected_effects.sort();
        expected_effects.dedup();
        let mut has_test = false;
        for item in items {
            if let ast::Item::Forge(f) = item {
                if f.name.ends_with("_test") {
                    has_test = f.attributes.iter().any(|a| a.name == "test");
                    for eff in &expected_effects {
                        assert!(f.effects.contains(eff));
                    }
                    assert!(f.effects.len() >= expected_effects.len());
                }
            }
        }

        assert!(has_test);
    }

    #[test]
    fn test_lower_declarative_macro_and_expand_call() {
        let source = r#"
            macro add_one(x) { x + 1 }

            forge main() {
                let y = add_one!(41)
            }
        "#;

        let tokens = tokenize(source);
        let mut parser = Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();

        let lowerer = Lowerer::new(source);
        let module = lowerer.lower_module(&cst);

        assert!(
            module
                .items
                .iter()
                .any(|item| matches!(item, ast::Item::Macro(m) if m.name == "add_one")),
            "module should contain lowered macro declaration"
        );

        let main_item = module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Forge(f) if f.name == "main"))
            .expect("expected main forge");
        let main = as_forge_item(main_item);

        let body = main.body.as_ref().expect("main should have body");
        let let_stmt = body
            .stmts
            .iter()
            .find(|stmt| matches!(stmt, ast::Stmt::Let { .. }))
            .expect("expected let statement");
        let let_init = let_stmt_init(let_stmt);

        let block = as_block_expr(let_init);
        let (lhs, rhs) = binary_add_parts(block.expr.as_deref());
        assert!(matches!(lhs, ast::Expr::Literal(ast::Literal::Int(41))));
        assert!(matches!(rhs, ast::Expr::Literal(ast::Literal::Int(1))));
    }

    #[test]
    fn test_lower_visibility_variants_on_forge() {
        let cases = vec![
            (
                "open forge f() {}",
                ast::Visibility::Open,
                "open visibility",
            ),
            (
                "hidden forge f() {}",
                ast::Visibility::Hidden,
                "hidden visibility",
            ),
            ("pkg forge f() {}", ast::Visibility::Pkg, "pkg visibility"),
            (
                "pkg(core::net) forge f() {}",
                ast::Visibility::PkgPath(vec!["core".to_string(), "net".to_string()]),
                "pkg(path) visibility",
            ),
        ];

        for (source, expected, label) in cases {
            let cst = parse_decl_node(source);
            let lowerer = Lowerer::new(source);
            let items = lowerer.lower_item(&cst);

            let forge_item = items
                .into_iter()
                .find(|item| matches!(item, ast::Item::Forge(_)))
                .expect("expected forge item");
            let forge = into_forge_item(forge_item);

            assert_eq!(forge.visibility, expected, "unexpected result for {label}");
        }
    }

    #[test]
    fn test_lower_macro_variadic_and_bridge_static_items() {
        let macro_source = "macro gather(..args) { args }";
        let macro_cst = parse_decl_node(macro_source);
        let lowerer = Lowerer::new(macro_source);
        let mut items = lowerer.lower_item(&macro_cst);

        let first_item = items.remove(0);
        let mac = into_macro_item(first_item);
        assert_eq!(mac.name, "gather");
        assert_eq!(mac.params.len(), 1);
        assert!(mac.params[0].is_variadic);

        let bridge_source = "bridge \"C\" { forge f() {} shape S {} static ~x: i32 = 1 }";
        let bridge_cst = parse_decl_node(bridge_source);
        let bridge_lowerer = Lowerer::new(bridge_source);
        let mut bridge_items = bridge_lowerer.lower_item(&bridge_cst);

        let first_bridge_item = bridge_items.remove(0);
        let bridge = into_bridge_item(first_bridge_item);

        assert_eq!(bridge.abi.as_deref(), Some("C"));
        assert!(bridge
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Forge(f) if f.name == "f")));
        assert!(bridge
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Shape(s) if s.name == "S")));

        let static_item = bridge
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Static(_)))
            .expect("expected static item inside bridge");
        let lowered_static = as_static_item(static_item);
        assert_eq!(lowered_static.name, "x");
        assert!(lowered_static.is_mut);
        assert!(matches!(lowered_static.ty, ast::Type::Prim(ref n) if n == "i32"));
        assert!(matches!(
            lowered_static.value,
            Some(ast::Expr::Literal(ast::Literal::Int(1)))
        ));
    }

    #[test]
    fn test_lower_draw_and_type_forms() {
        let draw_source = "draw std::io::*;";
        let draw_cst = parse_decl_node(draw_source);
        let draw_lowerer = Lowerer::new(draw_source);
        let mut items = draw_lowerer.lower_item(&draw_cst);

        let first_item = items.remove(0);
        assert!(matches!(
            first_item,
            ast::Item::Draw(ref draw)
                if draw.path == vec!["std".to_string(), "io".to_string()] && draw.is_wildcard
        ));

        let lower_opt = Lowerer::new("?i32");
        let opt = lower_opt.lower_type(&parse_type_node("?i32"));
        assert!(matches!(opt, ast::Type::Optional(_)));

        let lower_ptr = Lowerer::new("*~i32");
        let ptr = lower_ptr.lower_type(&parse_type_node("*~i32"));
        assert!(matches!(ptr, ast::Type::Pointer(_, true)));

        let lower_witness = Lowerer::new("Witness<i32>");
        let witness = lower_witness.lower_type(&parse_type_node("Witness<i32>"));
        assert!(matches!(witness, ast::Type::Witness(_)));

        let lower_path = Lowerer::new("Vec<i32>");
        let path_ty = lower_path.lower_type(&parse_type_node("Vec<i32>"));
        assert!(matches!(path_ty, ast::Type::Path(path, _) if path == vec!["Vec"]));

        let lower_cascade = Lowerer::new("i32");
        let cascade_node = SyntaxNode::new(
            NodeKind::UnaryExpr,
            vec![
                SyntaxElement::Token(Token::new(
                    TokenKind::Bang,
                    Span::new(BytePos(0), BytePos(1), SourceId(0)),
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(Token::new(
                        TokenKind::Ident,
                        Span::new(BytePos(0), BytePos(3), SourceId(0)),
                    ))],
                )),
            ],
        );
        let cascade = lower_cascade.lower_type(&cascade_node);
        assert!(matches!(cascade, ast::Type::Cascade(_)));

        let unknown_lowerer = Lowerer::new("");
        let unknown = unknown_lowerer.lower_type(&SyntaxNode::new(NodeKind::Error, vec![]));
        assert!(matches!(unknown, ast::Type::Error));
    }

    #[test]
    fn test_lower_pattern_forms() {
        let lowerer = Lowerer::new("~x");
        let mut_pat = lowerer.lower_pattern(&parse_pattern_node("~x"));
        assert!(matches!(
            mut_pat,
            ast::Pattern::Ident(name, true, _) if name == "x"
        ));

        let tuple_lowerer = Lowerer::new("(a, b)");
        let tuple = tuple_lowerer.lower_pattern(&parse_pattern_node("(a, b)"));
        assert!(matches!(tuple, ast::Pattern::Tuple(parts) if parts.len() == 2));

        let slice_lowerer = Lowerer::new("[x, ..rest]");
        let slice = slice_lowerer.lower_pattern(&parse_pattern_node("[x, ..rest]"));
        assert!(
            matches!(slice, ast::Pattern::Slice(parts) if parts.iter().any(|p| matches!(p, ast::Pattern::Rest(n) if n == "rest")))
        );

        let lit_lowerer = Lowerer::new("1");
        let lit = lit_lowerer.lower_pattern(&parse_pattern_node("1"));
        assert!(matches!(lit, ast::Pattern::Literal(ast::Literal::Int(1))));

        let wildcard_lowerer = Lowerer::new("_");
        let wildcard = wildcard_lowerer.lower_pattern(&parse_pattern_node("_"));
        assert!(matches!(wildcard, ast::Pattern::Wildcard));

        let variant_lowerer = Lowerer::new("  Some(node)");
        let variant = variant_lowerer.lower_pattern(&parse_pattern_node("  Some(node)"));
        assert!(matches!(
            variant,
            ast::Pattern::Variant(ref name, ref args)
                if name == "Some"
                    && matches!(args.as_slice(), [ast::Pattern::Ident(n, false, _)] if n == "node")
        ));
    }

    #[test]
    fn test_lower_pipeline_coalesce_and_optional_chain_exprs() {
        let source = "x |> f";
        let lowerer = Lowerer::new(source);
        let expr = lowerer.lower_expr(&parse_expr_node(source));
        assert!(matches!(
            expr,
            ast::Expr::Call(ref callee, ref args)
                if matches!(callee.as_ref(), ast::Expr::Ident(ref n, _) if n == "f")
                    && args.len() == 1
                    && matches!(args[0].value, ast::Expr::Ident(ref n, _) if n == "x")
        ));

        let source = "x |> f(1)";
        let lowerer = Lowerer::new(source);
        let expr = lowerer.lower_expr(&parse_expr_node(source));
        assert!(matches!(
            expr,
            ast::Expr::Call(ref callee, ref args)
                if matches!(callee.as_ref(), ast::Expr::Ident(ref n, _) if n == "f")
                    && args.len() == 2
                    && matches!(args[0].value, ast::Expr::Ident(ref n, _) if n == "x")
        ));

        let source = "x ?? y";
        let lowerer = Lowerer::new(source);
        let expr = lowerer.lower_expr(&parse_expr_node(source));
        assert!(matches!(
            expr,
            ast::Expr::Branch {
                ref target,
                ref arms
            } if matches!(target.as_ref(), ast::Expr::Ident(ref n, _) if n == "x")
                && arms.len() == 4
        ));

        let source = "obj?.field";
        let lowerer = Lowerer::new(source);
        let expr = lowerer.lower_expr(&parse_expr_node(source));
        assert!(matches!(
            expr,
            ast::Expr::Branch { ref arms, .. } if arms.len() == 2
        ));
    }

    #[test]
    fn test_lower_special_expression_forms() {
        let given_src = "given true { 1 } else given false { 2 }";
        let lowerer = Lowerer::new(given_src);
        let given_expr = lowerer.lower_expr(&parse_expr_node(given_src));
        assert!(matches!(
            given_expr,
            ast::Expr::Given {
                else_expr: Some(_),
                ..
            }
        ));

        let branch_src = "branch x { y given true => 1, _ => 2 }";
        let lowerer = Lowerer::new(branch_src);
        let branch_expr = lowerer.lower_expr(&parse_expr_node(branch_src));
        assert!(matches!(
            branch_expr,
            ast::Expr::Branch { ref arms, .. } if !arms.is_empty()
        ));

        fn sp(lo: u32, hi: u32) -> Span {
            Span::new(BytePos(lo), BytePos(hi), SourceId(0))
        }

        let manual_source = "xy";
        let lowerer = Lowerer::new(manual_source);
        let manual_branch = SyntaxNode::new(
            NodeKind::BranchExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(Token::new(TokenKind::Ident, sp(0, 1)))],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Pattern,
                    vec![SyntaxElement::Token(Token::new(TokenKind::Ident, sp(1, 2)))],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Literal,
                    vec![SyntaxElement::Token(Token::new(TokenKind::True, sp(0, 0)))],
                )),
                SyntaxElement::Token(Token::new(TokenKind::FatArrow, sp(0, 0))),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Literal,
                    vec![SyntaxElement::Token(Token::new(TokenKind::False, sp(0, 0)))],
                )),
            ],
        );

        let manual_expr = lowerer.lower_expr(&manual_branch);
        assert!(matches!(
            manual_expr,
            ast::Expr::Branch { ref arms, .. } if arms.len() == 1 && arms[0].guard.is_some()
        ));

        let zone_src = "zone arena { 1 }";
        let lowerer = Lowerer::new(zone_src);
        let zone_expr = lowerer.lower_expr(&parse_expr_node(zone_src));
        assert!(matches!(zone_expr, ast::Expr::Zone { ref name, .. } if name == "arena"));

        let seek_src = "seek { 1 } catch err { 2 }";
        let lowerer = Lowerer::new(seek_src);
        let seek_expr = lowerer.lower_expr(&parse_expr_node(seek_src));
        assert!(matches!(
            seek_expr,
            ast::Expr::Seek {
                catch_var: Some(ref n),
                catch_body: Some(_),
                ..
            } if n == "err"
        ));

        let bind_src = "bind |x, y| x";
        let lowerer = Lowerer::new(bind_src);
        let bind_expr = lowerer.lower_expr(&parse_expr_node(bind_src));
        assert!(matches!(
            bind_expr,
            ast::Expr::Bind { ref params, .. } if params == &vec!["x".to_string(), "y".to_string()]
        ));

        let raw_src = "raw { 1 }";
        let lowerer = Lowerer::new(raw_src);
        let raw_expr = lowerer.lower_expr(&parse_expr_node(raw_src));
        assert!(matches!(raw_expr, ast::Expr::Raw(_)));
    }

    #[test]
    fn test_lower_macro_call_variants_and_variadic_expansion_fallback() {
        let asm_src = "asm!(\"nop\")";
        let lowerer = Lowerer::new(asm_src);
        let asm_expr = lowerer.lower_expr(&parse_expr_node(asm_src));
        assert!(matches!(
            asm_expr,
            ast::Expr::Call(ref callee, ref args)
                if matches!(callee.as_ref(), ast::Expr::Ident(ref n, _) if n == "asm")
                    && args.len() == 1
        ));

        let unknown_src = "does_not_exist!(1)";
        let lowerer = Lowerer::new(unknown_src);
        let unknown_expr = lowerer.lower_expr(&parse_expr_node(unknown_src));
        assert!(matches!(
            unknown_expr,
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let module_src = r#"
            macro gather(..args) { args }
            forge main() {
                let x = gather!(1, 2)
            }
        "#;
        let tokens = tokenize(module_src);
        let mut parser = Parser::new(tokens, module_src.to_string());
        parser.source = module_src.to_string();
        let cst = parser.parse_source_file();

        let lowerer = Lowerer::new(module_src);
        let module = lowerer.lower_module(&cst);

        let main_item = module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Forge(f) if f.name == "main"))
            .expect("expected main forge");
        let main = as_forge_item(main_item);

        let body = main.body.as_ref().expect("main should have body");
        let let_stmt = body
            .stmts
            .iter()
            .find(|stmt| matches!(stmt, ast::Stmt::Let { .. }))
            .expect("expected let statement");
        let init = let_stmt_init(let_stmt);

        assert!(matches!(init, ast::Expr::Literal(ast::Literal::Nil)));
    }

    #[test]
    fn test_lower_call_witness_new_from_manual_cst() {
        fn sp(lo: u32, hi: u32) -> Span {
            Span::new(BytePos(lo), BytePos(hi), SourceId(0))
        }

        let source = "Witnessi32new";
        let lowerer = Lowerer::new(source);

        let witness_ident = SyntaxNode::new(
            NodeKind::Ident,
            vec![SyntaxElement::Token(Token::new(TokenKind::Ident, sp(0, 7)))],
        );
        let i32_ident = SyntaxNode::new(
            NodeKind::Ident,
            vec![SyntaxElement::Token(Token::new(
                TokenKind::Ident,
                sp(7, 10),
            ))],
        );
        let generic_arg = SyntaxNode::new(
            NodeKind::GenericArg,
            vec![SyntaxElement::Node(i32_ident.clone())],
        );
        let generic_args = SyntaxNode::new(
            NodeKind::GenericArgs,
            vec![SyntaxElement::Node(generic_arg)],
        );
        let witness_type = SyntaxNode::new(
            NodeKind::Type,
            vec![
                SyntaxElement::Node(witness_ident),
                SyntaxElement::Node(generic_args),
            ],
        );
        let member = SyntaxNode::new(
            NodeKind::MemberExpr,
            vec![
                SyntaxElement::Node(witness_type),
                SyntaxElement::Token(Token::new(TokenKind::Dot, sp(10, 11))),
                SyntaxElement::Token(Token::new(TokenKind::Ident, sp(10, 13))),
            ],
        );
        let call = SyntaxNode::new(
            NodeKind::CallExpr,
            vec![
                SyntaxElement::Node(member),
                SyntaxElement::Token(Token::new(TokenKind::OpenParen, sp(13, 14))),
                SyntaxElement::Token(Token::new(TokenKind::CloseParen, sp(14, 15))),
            ],
        );

        let expr = lowerer.lower_expr(&call);
        assert!(matches!(expr, ast::Expr::WitnessNew(_)));
    }

    #[test]
    fn test_lower_non_typeck_decl_and_impl_paths() {
        fn lower_from(source: &str) -> ast::Module {
            let tokens = tokenize(source);
            let mut parser = Parser::new(tokens, source.to_string());
            parser.source = source.to_string();
            let cst = parser.parse_source_file();
            Lowerer::new(source).lower_module(&cst)
        }

        let weave_module = lower_from(
            r#"
            @doc("weave")
            weave Renderable: Base + Debug {
                type Item = i32
                forge render(self) !io { give 0 }
            }
        "#,
        );
        let weave_item = weave_module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Weave(_)))
            .expect("expected weave declaration");
        let weave_decl = as_weave_item(weave_item);
        assert!(weave_decl
            .associated_types
            .iter()
            .any(|name| name == "Item"));
        assert!(weave_decl.methods.iter().any(|f| f.name == "render"));
        assert!(!weave_decl.attributes.is_empty());

        let ward_module = lower_from(
            r#"
            @sealed
            ward Core {
                forge helper() { give 0 }
            }
        "#,
        );
        let ward_item = ward_module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Ward(_)))
            .expect("expected ward declaration");
        let ward = as_ward_item(ward_item);
        assert!(!ward.items.is_empty());
        assert!(!ward.attributes.is_empty());

        let scroll_module = lower_from("scroll Color { Red, Green, Blue }");
        assert!(scroll_module
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Scroll(_))));

        let impl_with_weave_module = lower_from(
            r#"
            weave Renderable for Widget {
                type Assoc = i32
                forge render(self) { give }
            }
        "#,
        );
        let impl_with_weave_item = impl_with_weave_module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Impl(_)))
            .expect("expected weave-based impl block");
        let impl_with_weave = as_impl_item(impl_with_weave_item);
        assert!(impl_with_weave
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Alias(_))));
        assert!(impl_with_weave
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Forge(_))));

        let impl_without_weave_module = lower_from(
            r#"
            impl Widget {
                forge touch(self) { give }
            }
        "#,
        );
        let impl_without_weave_item = impl_without_weave_module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Impl(_)))
            .expect("expected impl block without for-clause");
        let impl_without_weave = as_impl_item(impl_without_weave_item);
        assert!(impl_without_weave.weave.is_none());
        assert!(impl_without_weave
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Forge(_))));

        let draw_module = lower_from("draw std/io::*;");
        assert!(draw_module
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Draw(_))));

        let tail_module = lower_from(
            r#"
            type MaybeI32 = ?i32

            @tag
            static ~COUNTER: i32 = 1

            @note
            echo { 1 }
        "#,
        );
        assert!(tail_module
            .items
            .iter()
            .any(|item| matches!(item, ast::Item::Alias(_))));

        let static_entry = tail_module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Static(_)))
            .expect("expected static declaration");
        let static_item = as_static_item(static_entry);
        assert_eq!(static_item.name, "COUNTER");
        assert!(static_item.is_mut);
        assert!(!static_item.attributes.is_empty());
        assert!(matches!(static_item.ty, ast::Type::Prim(ref n) if n == "i32"));
        assert!(matches!(
            static_item.value,
            Some(ast::Expr::Literal(ast::Literal::Int(1)))
        ));

        let echo_entry = tail_module
            .items
            .iter()
            .find(|item| matches!(item, ast::Item::Echo(_)))
            .expect("expected echo declaration");
        let echo_item = as_echo_item(echo_entry);
        assert!(matches!(
            echo_item.body.expr.as_deref(),
            Some(ast::Expr::Literal(ast::Literal::Int(1)))
        ));

        let effect_lowerer = Lowerer::new("pure");
        let pure_effect = SyntaxNode::new(
            NodeKind::Effect,
            vec![SyntaxElement::Token(Token::new(
                TokenKind::Pure,
                Span::new(BytePos(0), BytePos(4), SourceId(0)),
            ))],
        );
        assert_eq!(effect_lowerer.lower_effect(&pure_effect), "pure");
        assert_eq!(
            effect_lowerer.lower_effect(&SyntaxNode::new(NodeKind::Effect, vec![])),
            ""
        );
    }

    #[test]
    fn test_desugar_macro_and_substitution_helper_branches() {
        fn sp(lo: u32, hi: u32) -> Span {
            Span::new(BytePos(lo), BytePos(hi), SourceId(0))
        }

        let lowerer = Lowerer::new("mx");

        let fallback_pipeline = lowerer.desugar_pipeline(
            ast::Expr::Ident("x".to_string(), Span::dummy()),
            ast::Expr::Literal(ast::Literal::Int(1)),
        );
        assert!(matches!(fallback_pipeline, ast::Expr::Call(_, _)));

        let macro_call = SyntaxNode::new(
            NodeKind::MacroCall,
            vec![
                SyntaxElement::Token(Token::new(TokenKind::Ident, sp(0, 1))),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Arg,
                    vec![SyntaxElement::Node(SyntaxNode::new(
                        NodeKind::Ident,
                        vec![SyntaxElement::Token(Token::new(TokenKind::Ident, sp(1, 2)))],
                    ))],
                )),
            ],
        );
        let (macro_name, macro_args) = lowerer.lower_macro_call(&macro_call);
        assert_eq!(macro_name, "m");
        assert_eq!(macro_args.len(), 1);

        let macro_decl = ast::MacroDecl {
            attributes: vec![],
            name: "single".to_string(),
            params: vec![ast::MacroParam {
                name: "x".to_string(),
                is_variadic: false,
                span: Span::dummy(),
            }],
            body: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
                span: Span::dummy(),
            },
            span: Span::dummy(),
        };
        let mismatch = lowerer.expand_macro_call(&macro_decl, &[]);
        assert!(matches!(mismatch, ast::Expr::Literal(ast::Literal::Nil)));

        let mut subst = std::collections::HashMap::new();
        subst.insert("x".to_string(), ast::Expr::Literal(ast::Literal::Int(7)));

        let replaced_ident =
            lowerer.substitute_expr(&ast::Expr::Ident("x".to_string(), Span::dummy()), &subst);
        assert!(matches!(
            replaced_ident,
            ast::Expr::Literal(ast::Literal::Int(7))
        ));

        let untouched_ident =
            lowerer.substitute_expr(&ast::Expr::Ident("y".to_string(), Span::dummy()), &subst);
        assert!(matches!(untouched_ident, ast::Expr::Ident(ref name, _) if name == "y"));

        let _ = lowerer.substitute_stmt(
            &ast::Stmt::Expr(ast::Expr::Ident("x".to_string(), Span::dummy())),
            &subst,
        );
        let _ = lowerer.substitute_stmt(
            &ast::Stmt::Let {
                pat: ast::Pattern::Ident("v".to_string(), false, Span::dummy()),
                ty: Some(ast::Type::Prim("i32".to_string())),
                init: Some(ast::Expr::Ident("x".to_string(), Span::dummy())),
                span: Span::dummy(),
            },
            &subst,
        );

        let _ = lowerer.substitute_block(
            &ast::Block {
                stmts: vec![ast::Stmt::Expr(ast::Expr::Ident(
                    "x".to_string(),
                    Span::dummy(),
                ))],
                expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
                span: Span::dummy(),
            },
            &subst,
        );

        let branch_arms = vec![ast::Arm {
            pattern: ast::Pattern::Wildcard,
            guard: Some(ast::Expr::Ident("x".to_string(), Span::dummy())),
            body: ast::Expr::Ident("x".to_string(), Span::dummy()),
            span: Span::dummy(),
        }];

        let samples = vec![
            ast::Expr::Binary(
                ast::BinaryOp::Add,
                Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            ),
            ast::Expr::Unary(
                ast::UnaryOp::Neg,
                Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
            ),
            ast::Expr::Call(
                Box::new(ast::Expr::Ident("f".to_string(), Span::dummy())),
                vec![ast::Arg {
                    label: Some("arg".to_string()),
                    value: ast::Expr::Ident("x".to_string(), Span::dummy()),
                    span: Span::dummy(),
                }],
            ),
            ast::Expr::Member(
                Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                "field".to_string(),
                Span::dummy(),
            ),
            ast::Expr::Block(ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
                span: Span::dummy(),
            }),
            ast::Expr::Given {
                cond: Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                then_block: ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
                    span: Span::dummy(),
                },
                else_expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
            },
            ast::Expr::While {
                cond: Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                body: ast::Block {
                    stmts: vec![],
                    expr: None,
                    span: Span::dummy(),
                },
            },
            ast::Expr::Zone {
                name: "arena".to_string(),
                body: ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
                    span: Span::dummy(),
                },
            },
            ast::Expr::Each {
                var: "it".to_string(),
                iter: Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                body: ast::Block {
                    stmts: vec![],
                    expr: None,
                    span: Span::dummy(),
                },
            },
            ast::Expr::Bind {
                params: vec!["x".to_string()],
                body: Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
            },
            ast::Expr::Branch {
                target: Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                arms: branch_arms,
            },
            ast::Expr::Seek {
                body: ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
                    span: Span::dummy(),
                },
                catch_var: Some("err".to_string()),
                catch_body: Some(ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
                    span: Span::dummy(),
                }),
            },
            ast::Expr::Raw(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
            ast::Expr::Return(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
            ast::Expr::StructLiteral {
                path: ast::Type::Prim("Point".to_string()),
                fields: vec![(
                    "x".to_string(),
                    ast::Expr::Ident("x".to_string(), Span::dummy()),
                )],
            },
            ast::Expr::Cascade {
                expr: Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                context: Some(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
            },
            ast::Expr::Tide(Box::new(ast::Expr::Ident("x".to_string(), Span::dummy()))),
            ast::Expr::Path(vec!["P".to_string()], vec![]),
        ];

        for expr in samples {
            let _ = lowerer.substitute_expr(&expr, &subst);
        }
    }

    #[test]
    fn test_manual_lower_pattern_and_expr_edge_paths() {
        let lowerer = Lowerer::new("ab");

        let pat_a = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
        );
        let pat_b = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
        );

        let or_node = SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                SyntaxElement::Node(pat_a.clone()),
                SyntaxElement::Token(mk_token(TokenKind::Bar, 0, 0)),
                SyntaxElement::Node(pat_b.clone()),
            ],
        );
        assert!(matches!(
            lowerer.lower_pattern(&or_node),
            ast::Pattern::Or(parts) if parts.len() == 2
        ));

        let struct_like = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::OpenBrace, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_pattern(&struct_like),
            ast::Pattern::Struct { .. }
        ));

        let wildcard_like = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_pattern(&wildcard_like),
            ast::Pattern::Wildcard
        ));

        let str_lowerer = Lowerer::new("\"s\"");
        let str_node = SyntaxNode::new(
            NodeKind::Literal,
            vec![SyntaxElement::Token(mk_token(
                TokenKind::Str { terminated: true },
                0,
                3,
            ))],
        );
        assert!(matches!(
            str_lowerer.lower_expr(&str_node),
            ast::Expr::Literal(ast::Literal::Str(_))
        ));

        let true_lowerer = Lowerer::new("true");
        let true_node = SyntaxNode::new(
            NodeKind::Literal,
            vec![SyntaxElement::Token(mk_token(TokenKind::True, 0, 4))],
        );
        assert!(matches!(
            true_lowerer.lower_expr(&true_node),
            ast::Expr::Literal(ast::Literal::Bool(true))
        ));

        let false_lowerer = Lowerer::new("false");
        let false_node = SyntaxNode::new(
            NodeKind::Literal,
            vec![SyntaxElement::Token(mk_token(TokenKind::False, 0, 5))],
        );
        assert!(matches!(
            false_lowerer.lower_expr(&false_node),
            ast::Expr::Literal(ast::Literal::Bool(false))
        ));

        let nil_lowerer = Lowerer::new("nil");
        let nil_node = SyntaxNode::new(
            NodeKind::Literal,
            vec![SyntaxElement::Token(mk_token(TokenKind::Nil, 0, 3))],
        );
        assert!(matches!(
            nil_lowerer.lower_expr(&nil_node),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let unknown_lowerer = Lowerer::new("x");
        let unknown_node = SyntaxNode::new(
            NodeKind::Literal,
            vec![SyntaxElement::Token(mk_token(TokenKind::Unknown, 0, 1))],
        );
        assert!(matches!(
            unknown_lowerer.lower_expr(&unknown_node),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let expr_lowerer = Lowerer::new("ab");
        let ident_a = SyntaxNode::new(
            NodeKind::Ident,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
        );
        let ident_b = SyntaxNode::new(
            NodeKind::Ident,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
        );

        let binary_or = SyntaxNode::new(
            NodeKind::BinaryExpr,
            vec![
                SyntaxElement::Node(ident_a.clone()),
                SyntaxElement::Token(mk_token(TokenKind::Or, 0, 0)),
                SyntaxElement::Node(ident_b.clone()),
            ],
        );
        assert!(matches!(
            expr_lowerer.lower_expr(&binary_or),
            ast::Expr::Binary(ast::BinaryOp::Or, _, _)
        ));

        let unary_not = SyntaxNode::new(
            NodeKind::UnaryExpr,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Not, 0, 0)),
                SyntaxElement::Node(ident_a.clone()),
            ],
        );
        assert!(matches!(
            expr_lowerer.lower_expr(&unary_not),
            ast::Expr::Unary(ast::UnaryOp::Not, _)
        ));

        let unary_bitnot = SyntaxNode::new(
            NodeKind::UnaryExpr,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Tilde, 0, 0)),
                SyntaxElement::Node(ident_a.clone()),
            ],
        );
        assert!(matches!(
            expr_lowerer.lower_expr(&unary_bitnot),
            ast::Expr::Unary(ast::UnaryOp::BitNot, _)
        ));

        let call_lowerer = Lowerer::new("fx");
        let call_node = SyntaxNode::new(
            NodeKind::CallExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
            ],
        );
        let lowered_call = call_lowerer.lower_expr(&call_node);
        assert!(matches!(
            lowered_call,
            ast::Expr::Call(_, ref args) if args.len() == 1 && args[0].label.is_none()
        ));
    }

    #[test]
    fn test_manual_lower_param_variant_weave_and_impl_paths() {
        let lowerer = Lowerer::new("1argTUVW");

        let type_t = SyntaxNode::new(
            NodeKind::Type,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 4, 5))],
            ))],
        );
        let default_expr = SyntaxNode::new(
            NodeKind::Literal,
            vec![SyntaxElement::Token(mk_token(
                TokenKind::Int {
                    base: izel_lexer::Base::Decimal,
                    empty_int: false,
                },
                0,
                1,
            ))],
        );
        let param_node = SyntaxNode::new(
            NodeKind::ParamPart,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::DotDot, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 4)),
                SyntaxElement::Node(type_t.clone()),
                SyntaxElement::Token(mk_token(TokenKind::Equal, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0)),
                SyntaxElement::Node(default_expr),
            ],
        );
        let lowered_param = lowerer.lower_param(&param_node);
        assert!(lowered_param.is_variadic);
        assert!(lowered_param.default_value.is_some());

        let field_type = SyntaxNode::new(
            NodeKind::Type,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 5, 6))],
            ))],
        );
        let field_node = SyntaxNode::new(
            NodeKind::Field,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 6, 7)),
                SyntaxElement::Node(field_type),
            ],
        );
        let variant_node = SyntaxNode::new(
            NodeKind::Variant,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 7, 8)),
                SyntaxElement::Node(field_node),
            ],
        );
        let variant = lowerer.lower_variant(&variant_node);
        assert!(matches!(variant.fields, Some(ref f) if f.len() == 1));

        let weave_lowerer = Lowerer::new("ABCD");
        let type_a = SyntaxNode::new(
            NodeKind::Type,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
            ))],
        );
        let type_b = SyntaxNode::new(
            NodeKind::Type,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
            ))],
        );

        let weave_from_token = SyntaxNode::new(
            NodeKind::WeaveDecl,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Token(mk_token(TokenKind::Colon, 0, 0)),
                SyntaxElement::Node(type_b.clone()),
            ],
        );
        let lowered_weave_token = weave_lowerer.lower_weave(&weave_from_token);
        assert_eq!(lowered_weave_token.name, "A");
        assert_eq!(lowered_weave_token.parents.len(), 1);

        let weave_from_type = SyntaxNode::new(
            NodeKind::WeaveDecl,
            vec![
                SyntaxElement::Node(type_a.clone()),
                SyntaxElement::Token(mk_token(TokenKind::Colon, 0, 0)),
                SyntaxElement::Node(type_b.clone()),
            ],
        );
        let lowered_weave_type = weave_lowerer.lower_weave(&weave_from_type);
        assert_eq!(lowered_weave_type.name, "A");
        assert_eq!(lowered_weave_type.parents.len(), 1);

        let impl_from_types = SyntaxNode::new(
            NodeKind::ImplBlock,
            vec![
                SyntaxElement::Node(type_a.clone()),
                SyntaxElement::Node(type_b.clone()),
            ],
        );
        let lowered_impl_types = weave_lowerer.lower_impl(&impl_from_types);
        assert!(lowered_impl_types.weave.is_none());
        assert!(matches!(lowered_impl_types.target, ast::Type::Prim(ref n) if n == "A"));

        let impl_from_tokens = SyntaxNode::new(
            NodeKind::ImplBlock,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 2, 3)),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 3, 4)),
            ],
        );
        let lowered_impl_tokens = weave_lowerer.lower_impl(&impl_from_tokens);
        assert!(lowered_impl_tokens.weave.is_none());
        assert!(matches!(lowered_impl_tokens.target, ast::Type::Prim(ref n) if n == "C"));
    }

    #[test]
    fn test_manual_lower_misc_branch_paths() {
        let source = "abcdef";
        let lowerer = Lowerer::new(source);

        let attr = SyntaxNode::new(
            NodeKind::Attribute,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::At, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
            ],
        );
        let attrs = SyntaxNode::new(
            NodeKind::Attributes,
            vec![SyntaxElement::Node(attr.clone())],
        );

        let echo_node =
            SyntaxNode::new(NodeKind::EchoDecl, vec![SyntaxElement::Node(attr.clone())]);
        let echo = lowerer.lower_echo(&echo_node);
        assert_eq!(echo.attributes.len(), 1);

        let bridge_node = SyntaxNode::new(
            NodeKind::BridgeDecl,
            vec![
                SyntaxElement::Node(attr.clone()),
                SyntaxElement::Token(mk_token(TokenKind::Str { terminated: true }, 0, 1)),
            ],
        );
        let bridge = lowerer.lower_bridge(&bridge_node);
        assert_eq!(bridge.attributes.len(), 1);

        let visibility_node = SyntaxNode::new(
            NodeKind::ForgeDecl,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Pkg, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::OpenParen, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Token(mk_token(TokenKind::CloseParen, 0, 0)),
            ],
        );
        assert!(matches!(
            lowerer.lower_visibility(&visibility_node),
            ast::Visibility::PkgPath(ref p) if p == &vec!["a".to_string()]
        ));

        let arg_with_label = SyntaxNode::new(
            NodeKind::Arg,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Token(mk_token(TokenKind::Whitespace, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Colon, 0, 0)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
            ],
        );
        let lowered_arg = lowerer.lower_arg(&arg_with_label);
        assert_eq!(lowered_arg.label.as_deref(), Some("a"));

        let arg_ident_only = SyntaxNode::new(
            NodeKind::Arg,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 2, 3))],
        );
        let lowered_ident_only = lowerer.lower_arg(&arg_ident_only);
        assert!(matches!(
            lowered_ident_only.value,
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let empty_expr_stmt = SyntaxNode::new(
            NodeKind::ExprStmt,
            vec![SyntaxElement::Token(mk_token(TokenKind::Semicolon, 0, 0))],
        );
        let block = SyntaxNode::new(
            NodeKind::Block,
            vec![SyntaxElement::Node(empty_expr_stmt.clone())],
        );
        let lowered_block = lowerer.lower_block(&block);
        assert!(matches!(
            lowered_block.expr.as_deref(),
            Some(ast::Expr::Literal(ast::Literal::Nil))
        ));

        assert!(matches!(
            lowerer.lower_stmt(&empty_expr_stmt),
            ast::Stmt::Expr(ast::Expr::Literal(ast::Literal::Nil))
        ));
        assert!(matches!(
            lowerer.lower_stmt(&SyntaxNode::new(
                NodeKind::Arg,
                vec![SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0))],
            )),
            ast::Stmt::Expr(ast::Expr::Literal(ast::Literal::Nil))
        ));

        let tilde_without_name = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Tilde, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_pattern(&tilde_without_name),
            ast::Pattern::Wildcard
        ));

        let str_pattern_lowerer = Lowerer::new("\"x\"");
        let str_pattern = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(
                TokenKind::Str { terminated: true },
                0,
                3,
            ))],
        );
        assert!(matches!(
            str_pattern_lowerer.lower_pattern(&str_pattern),
            ast::Pattern::Literal(ast::Literal::Str(_))
        ));

        let bool_pattern_lowerer = Lowerer::new("true");
        let true_pattern = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::True, 0, 4))],
        );
        assert!(matches!(
            bool_pattern_lowerer.lower_pattern(&true_pattern),
            ast::Pattern::Literal(ast::Literal::Bool(true))
        ));

        let false_pattern_lowerer = Lowerer::new("false");
        let false_pattern = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::False, 0, 5))],
        );
        assert!(matches!(
            false_pattern_lowerer.lower_pattern(&false_pattern),
            ast::Pattern::Literal(ast::Literal::Bool(false))
        ));

        let nil_pattern_lowerer = Lowerer::new("nil");
        let nil_pattern = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Nil, 0, 3))],
        );
        assert!(matches!(
            nil_pattern_lowerer.lower_pattern(&nil_pattern),
            ast::Pattern::Literal(ast::Literal::Nil)
        ));

        let nested_pat = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
        );
        let variant_pattern = SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                SyntaxElement::Node(nested_pat.clone()),
                SyntaxElement::Token(mk_token(TokenKind::OpenParen, 0, 0)),
                SyntaxElement::Node(nested_pat),
            ],
        );
        assert!(matches!(
            lowerer.lower_pattern(&variant_pattern),
            ast::Pattern::Variant(_, args) if args.len() == 2
        ));

        let generic_arg_node = SyntaxNode::new(
            NodeKind::GenericArg,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
            ))],
        );
        let generic_args_node = SyntaxNode::new(
            NodeKind::GenericArgs,
            vec![SyntaxElement::Node(generic_arg_node)],
        );
        let type_path_node = SyntaxNode::new(
            NodeKind::Type,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2)),
                SyntaxElement::Node(generic_args_node.clone()),
            ],
        );
        assert!(matches!(
            lowerer.lower_type_path(&type_path_node),
            ast::Type::Path(path, args) if path == vec!["b".to_string()] && args.len() == 1
        ));
        assert!(matches!(
            lowerer.lower_element_type(&SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))),
            ast::Type::Error
        ));

        let ident_fallback = SyntaxNode::new(
            NodeKind::Ident,
            vec![SyntaxElement::Token(mk_token(TokenKind::Plus, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_expr(&ident_fallback),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let paren_fallback = SyntaxNode::new(NodeKind::ParenExpr, vec![]);
        assert!(matches!(
            lowerer.lower_expr(&paren_fallback),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let binary_too_short = SyntaxNode::new(
            NodeKind::BinaryExpr,
            vec![SyntaxElement::Token(mk_token(TokenKind::Whitespace, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_expr(&binary_too_short),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let binary_invalid_op = SyntaxNode::new(
            NodeKind::BinaryExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 2, 3))],
                )),
            ],
        );
        assert!(matches!(
            lowerer.lower_expr(&binary_invalid_op),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let raw_without_inner = SyntaxNode::new(NodeKind::RawExpr, vec![]);
        assert!(matches!(
            lowerer.lower_expr(&raw_without_inner),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let path_expr_with_generics = SyntaxNode::new(
            NodeKind::PathExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Node(generic_args_node),
            ],
        );
        assert!(matches!(
            lowerer.lower_expr(&path_expr_with_generics),
            ast::Expr::Path(path, args) if path == vec!["a".to_string()] && args.len() == 1
        ));

        let macro_call = SyntaxNode::new(
            NodeKind::MacroCall,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Arg,
                    vec![SyntaxElement::Node(SyntaxNode::new(
                        NodeKind::Ident,
                        vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                    ))],
                )),
            ],
        );
        let (macro_name, macro_args) = lowerer.lower_macro_call(&macro_call);
        assert_eq!(macro_name, "a");
        assert_eq!(macro_args.len(), 1);

        let alias_node = SyntaxNode::new(
            NodeKind::TypeAlias,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Node(type_path_node),
            ],
        );
        let alias = lowerer.lower_alias(&alias_node);
        assert!(matches!(alias.ty, ast::Type::Path(_, _)));

        let impl_node_with_attrs = SyntaxNode::new(
            NodeKind::ImplBlock,
            vec![
                SyntaxElement::Node(attrs),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
            ],
        );
        let lowered_impl = lowerer.lower_impl(&impl_node_with_attrs);
        assert!(!lowered_impl.attributes.is_empty());

        let effect_empty = lowerer.lower_effect(&SyntaxNode::new(NodeKind::Effect, vec![]));
        assert!(effect_empty.is_empty());
    }

    #[test]
    fn test_manual_remaining_ast_lower_line_paths() {
        let source = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let lowerer = Lowerer::new(source);

        let pkg_with_path = SyntaxNode::new(
            NodeKind::ForgeDecl,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Pkg, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::OpenParen, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Token(mk_token(TokenKind::CloseParen, 0, 0)),
            ],
        );
        assert!(matches!(
            lowerer.lower_visibility(&pkg_with_path),
            ast::Visibility::PkgPath(_)
        ));

        let pkg_with_node_in_path = SyntaxNode::new(
            NodeKind::ForgeDecl,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Pkg, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::OpenParen, 0, 0)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2)),
                SyntaxElement::Token(mk_token(TokenKind::CloseParen, 0, 0)),
            ],
        );
        assert!(matches!(
            lowerer.lower_visibility(&pkg_with_node_in_path),
            ast::Visibility::PkgPath(path) if path.len() == 1
        ));

        let pkg_without_path = SyntaxNode::new(
            NodeKind::ForgeDecl,
            vec![SyntaxElement::Token(mk_token(TokenKind::Pkg, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_visibility(&pkg_without_path),
            ast::Visibility::Pkg
        ));

        let visibility_break_on_node = SyntaxNode::new(
            NodeKind::ForgeDecl,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ForgeDecl,
                vec![],
            ))],
        );
        assert!(matches!(
            lowerer.lower_visibility(&visibility_break_on_node),
            ast::Visibility::Hidden
        ));

        let visibility_attr_node = SyntaxNode::new(
            NodeKind::ForgeDecl,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Attribute,
                vec![],
            ))],
        );
        assert!(matches!(
            lowerer.lower_visibility(&visibility_attr_node),
            ast::Visibility::Hidden
        ));

        let bridge_decl = parse_decl_node("bridge \"c\" { forge f() }");
        let bridge_items = Lowerer::new("bridge \"c\" { forge f() }").lower_item(&bridge_decl);
        assert!(!bridge_items.is_empty());

        let dual_decl = parse_decl_node(
            "dual shape D { forge encode(x: i32) { give x } forge decode(x: i32) { give x } }",
        );
        let dual_items = Lowerer::new(
            "dual shape D { forge encode(x: i32) { give x } forge decode(x: i32) { give x } }",
        )
        .lower_item(&dual_decl);
        assert!(!dual_items.is_empty());

        let generic_param = SyntaxNode::new(
            NodeKind::GenericParam,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Token(mk_token(TokenKind::Colon, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2)),
            ],
        );
        assert_eq!(lowerer.lower_generic_param(&generic_param).name, "a");

        let generic_param_with_node = SyntaxNode::new(
            NodeKind::GenericParam,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Token(mk_token(TokenKind::Colon, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2)),
            ],
        );
        assert_eq!(
            lowerer
                .lower_generic_param(&generic_param_with_node)
                .bounds
                .len(),
            1
        );

        let labeled_arg = SyntaxNode::new(
            NodeKind::Arg,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Token(mk_token(TokenKind::Whitespace, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Colon, 0, 0)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
            ],
        );
        let lowered_labeled_arg = lowerer.lower_arg(&labeled_arg);
        assert_eq!(lowered_labeled_arg.label.as_deref(), Some("a"));

        let unlabeled_arg = SyntaxNode::new(
            NodeKind::Arg,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Token(mk_token(TokenKind::Plus, 0, 0)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
            ],
        );
        assert!(lowerer.lower_arg(&unlabeled_arg).label.is_none());

        let block_expr_stmt = SyntaxNode::new(
            NodeKind::Block,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ExprStmt,
                vec![SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                ))],
            ))],
        );
        let lowered_block = lowerer.lower_block(&block_expr_stmt);
        assert!(lowered_block.expr.is_some());

        let block_expr_stmt_token_child = SyntaxNode::new(
            NodeKind::Block,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ExprStmt,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
            ))],
        );
        assert!(lowerer
            .lower_block(&block_expr_stmt_token_child)
            .expr
            .is_some());

        let block_last_ident_expr = SyntaxNode::new(
            NodeKind::Block,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
            ))],
        );
        assert!(lowerer.lower_block(&block_last_ident_expr).expr.is_some());

        let pattern_literal_fallback = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_pattern(&pattern_literal_fallback),
            ast::Pattern::Wildcard
        ));

        let p1 = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
        );
        let p2 = SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
        );
        let or_pattern = SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                SyntaxElement::Node(p1),
                SyntaxElement::Token(mk_token(TokenKind::Bar, 0, 0)),
                SyntaxElement::Node(p2),
            ],
        );
        assert!(matches!(
            lowerer.lower_pattern(&or_pattern),
            ast::Pattern::Or(parts) if parts.len() == 2
        ));

        let literal_with_node_child = SyntaxNode::new(
            NodeKind::Literal,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![],
            ))],
        );
        assert!(matches!(
            lowerer.lower_expr(&literal_with_node_child),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let ident_fallback = SyntaxNode::new(
            NodeKind::Ident,
            vec![SyntaxElement::Token(mk_token(TokenKind::Plus, 0, 0))],
        );
        assert!(matches!(
            lowerer.lower_expr(&ident_fallback),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let ident_with_node_child = SyntaxNode::new(
            NodeKind::Ident,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Literal,
                vec![],
            ))],
        );
        assert!(matches!(
            lowerer.lower_expr(&ident_with_node_child),
            ast::Expr::Literal(ast::Literal::Nil)
        ));

        let cascade_expr = SyntaxNode::new(
            NodeKind::CascadeExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Token(mk_token(TokenKind::Bang, 0, 0)),
                SyntaxElement::Token(mk_token(TokenKind::Or, 0, 0)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
            ],
        );
        assert!(matches!(
            lowerer.lower_expr(&cascade_expr),
            ast::Expr::Cascade {
                context: Some(_),
                ..
            }
        ));

        let cascade_without_context = SyntaxNode::new(
            NodeKind::CascadeExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Token(mk_token(TokenKind::Bang, 0, 0)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
            ],
        );
        assert!(matches!(
            lowerer.lower_expr(&cascade_without_context),
            ast::Expr::Cascade { context: None, .. }
        ));

        let witness_call = parse_expr_node("Witness<i32>.new()");
        let _ = Lowerer::new("Witness<i32>.new()").lower_expr(&witness_call);

        let non_witness_new_call = parse_expr_node("x.new()");
        let _ = Lowerer::new("x.new()").lower_expr(&non_witness_new_call);

        let plain_call = parse_expr_node("f(1)");
        let _ = Lowerer::new("f(1)").lower_expr(&plain_call);

        let token_callee_call = SyntaxNode::new(
            NodeKind::CallExpr,
            vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
        );
        let _ = lowerer.lower_expr(&token_callee_call);

        let branch_expr = parse_expr_node("branch x { _ given true => 1, _ => 0 }");
        let _ = Lowerer::new("branch x { _ given true => 1, _ => 0 }").lower_expr(&branch_expr);

        let branch_no_guard = parse_expr_node("branch x { _ => 1 }");
        let _ = Lowerer::new("branch x { _ => 1 }").lower_expr(&branch_no_guard);

        let manual_branch_no_guard = SyntaxNode::new(
            NodeKind::BranchExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Pattern,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 1, 2))],
                )),
                SyntaxElement::Token(mk_token(TokenKind::FatArrow, 0, 0)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Literal,
                    vec![SyntaxElement::Token(mk_token(
                        TokenKind::Int {
                            base: izel_lexer::Base::Decimal,
                            empty_int: false,
                        },
                        2,
                        3,
                    ))],
                )),
                SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0)),
            ],
        );
        let _ = lowerer.lower_expr(&manual_branch_no_guard);

        let generic_args = SyntaxNode::new(
            NodeKind::GenericArgs,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::GenericArg,
                vec![SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                ))],
            ))],
        );
        assert_eq!(lowerer.lower_generic_args(&generic_args).len(), 1);

        let generic_args_mixed = SyntaxNode::new(
            NodeKind::GenericArgs,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::GenericArg,
                    vec![
                        SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0)),
                        SyntaxElement::Node(SyntaxNode::new(
                            NodeKind::Literal,
                            vec![SyntaxElement::Token(mk_token(
                                TokenKind::Int {
                                    base: izel_lexer::Base::Decimal,
                                    empty_int: false,
                                },
                                2,
                                3,
                            ))],
                        )),
                    ],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
                )),
            ],
        );
        assert_eq!(lowerer.lower_generic_args(&generic_args_mixed).len(), 1);

        let draw_decl = parse_decl_node("draw a::*;");
        let draw_items = Lowerer::new("draw a::*;").lower_item(&draw_decl);
        assert!(!draw_items.is_empty());

        let draw_with_node = SyntaxNode::new(
            NodeKind::DrawDecl,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
            ))],
        );
        let _ = lowerer.lower_draw(&draw_with_node);

        let effect_node = SyntaxNode::new(
            NodeKind::Effect,
            vec![SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0))],
        );
        assert!(lowerer.lower_effect(&effect_node).is_empty());

        let effect_with_node = SyntaxNode::new(
            NodeKind::Effect,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1))],
            ))],
        );
        assert!(lowerer.lower_effect(&effect_with_node).is_empty());

        let macro_call_node = SyntaxNode::new(
            NodeKind::MacroCall,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Arg,
                    vec![SyntaxElement::Node(SyntaxNode::new(
                        NodeKind::Literal,
                        vec![SyntaxElement::Token(mk_token(
                            TokenKind::Int {
                                base: izel_lexer::Base::Decimal,
                                empty_int: false,
                            },
                            1,
                            2,
                        ))],
                    ))],
                )),
            ],
        );
        let (_, args) = lowerer.lower_macro_call(&macro_call_node);
        assert_eq!(args.len(), 1);

        let macro_call_with_token_arg = SyntaxNode::new(
            NodeKind::MacroCall,
            vec![
                SyntaxElement::Token(mk_token(TokenKind::Ident, 0, 1)),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Arg,
                    vec![
                        SyntaxElement::Token(mk_token(TokenKind::Comma, 0, 0)),
                        SyntaxElement::Node(SyntaxNode::new(
                            NodeKind::Literal,
                            vec![SyntaxElement::Token(mk_token(
                                TokenKind::Int {
                                    base: izel_lexer::Base::Decimal,
                                    empty_int: false,
                                },
                                1,
                                2,
                            ))],
                        )),
                    ],
                )),
            ],
        );
        let (_, token_arg_args) = lowerer.lower_macro_call(&macro_call_with_token_arg);
        assert_eq!(token_arg_args.len(), 1);
    }

    #[test]
    fn lower_cascade_10_level_chain_and_custom_message_override() {
        fn lower_expr_src(src: &str) -> ast::Expr {
            let tokens = tokenize(src);
            let mut parser = Parser::new(tokens, src.to_string());
            parser.source = src.to_string();
            let cst = parser.parse_source_file();
            let mut module = Lowerer::new(src).lower_module(&cst);
            let item = module.items.remove(0);
            let ast::Item::Forge(f) = item else { panic!() };
            *f.body.expect("body").expr.expect("expr")
        }

        // Build a 10-level deep `!` cascade chain and verify all 10 levels lower.
        let lowered_chain = lower_expr_src("forge f() { leaf!!!!!!!!!! }");
        let mut depth = 0;
        let mut cursor = &lowered_chain;
        while let ast::Expr::Cascade { expr, context } = cursor {
            assert!(context.is_none());
            depth += 1;
            cursor = expr;
        }
        assert_eq!(depth, 10);

        // Verify `result! or "custom"` overrides the cascade context at that level.
        let override_expr = lower_expr_src(r#"forge f() { result! or "custom" }"#);
        assert!(matches!(
            override_expr,
            ast::Expr::Cascade { ref expr, context: Some(ref ctx) }
                if matches!(&**expr, ast::Expr::Ident(name, _) if name == "result")
                    && matches!(&**ctx, ast::Expr::Literal(ast::Literal::Str(msg)) if msg == "\"custom\"")
        ));
    }

    #[test]
    fn test_lower_remaining_edge_cases_and_macro_assign_subst() {
        let dummy = SyntaxNode::new(NodeKind::Error, vec![]);
        let tok = |k: TokenKind| {
            SyntaxElement::Token(izel_lexer::Token {
                kind: k,
                span: Span::dummy(),
            })
        };

        // 1. Effectful dual in lower_module -> line 47
        let src_dual = "dual Codec { forge encode() ! io {} forge decode() ! io {} }";
        let mut lx = izel_lexer::Lexer::new(src_dual, izel_span::SourceId(0));
        let mut toks = vec![];
        loop {
            let t = lx.next_token();
            let eof = t.kind == TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src_dual.to_string()).parse_source_file();
        let lowerer = Lowerer::new(src_dual);
        let module = lowerer.lower_module(&cst);
        assert!(module.items.len() >= 2);

        // 2. Macro with Stmt::Assign substitution -> lines 2133-2137
        let mut subst = std::collections::HashMap::default();
        subst.insert(
            "x".to_string(),
            ast::Expr::Ident("y".to_string(), Span::dummy()),
        );
        let assign_stmt = ast::Stmt::Assign {
            target: ast::Expr::Ident("x".to_string(), Span::dummy()),
            expr: ast::Expr::Ident("x".to_string(), Span::dummy()),
            span: Span::dummy(),
        };
        let sub_stmt = lowerer.substitute_stmt(&assign_stmt, &subst);
        assert!(matches!(sub_stmt, ast::Stmt::Assign { .. }));

        // 3. Branch arm with guard + duplicate effects + weave parent
        let src_misc = "
            weave Child : Parent1, Parent2 { forge req(); }
            forge test_branch(x: i32) -> i32 ! io, io {
                branch x {
                    1 if true => 10,
                    _ => 20,
                }
            }
        ";
        let mut lx2 = izel_lexer::Lexer::new(src_misc, izel_span::SourceId(0));
        let mut toks2 = vec![];
        loop {
            let t = lx2.next_token();
            let eof = t.kind == TokenKind::Eof;
            toks2.push(t);
            if eof {
                break;
            }
        }
        let cst2 = izel_parser::Parser::new(toks2, src_misc.to_string()).parse_source_file();
        let lowerer2 = Lowerer::new(src_misc);
        let _ = lowerer2.lower_module(&cst2);

        // 4. Manual CST nodes with unexpected dummy children to hit fallback/false branches
        let _ = lowerer.lower_dual(&SyntaxNode::new(
            NodeKind::DualDecl,
            vec![
                SyntaxElement::Node(dummy.clone()),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::GenericParams,
                    vec![SyntaxElement::Node(dummy.clone())],
                )),
            ],
        ));
        let _ = lowerer.lower_stmt(&SyntaxNode::new(
            NodeKind::LetStmt,
            vec![SyntaxElement::Node(dummy.clone())],
        ));
        let _ = lowerer.lower_type(&SyntaxNode::new(
            NodeKind::Type,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Ident,
                    vec![tok(TokenKind::Ident)],
                )),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Type,
                    vec![tok(TokenKind::Star), tok(TokenKind::Ident)],
                )),
            ],
        ));
        let _ = lowerer.lower_pattern(&SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                tok(TokenKind::OpenParen),
                SyntaxElement::Node(dummy.clone()),
                tok(TokenKind::CloseParen),
            ],
        ));
        let _ = lowerer.lower_pattern(&SyntaxNode::new(
            NodeKind::Pattern,
            vec![tok(TokenKind::Bar), SyntaxElement::Node(dummy.clone())],
        ));
        let _ = lowerer.lower_pattern(&SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                tok(TokenKind::Ident),
                tok(TokenKind::OpenParen),
                SyntaxElement::Node(dummy.clone()),
                tok(TokenKind::CloseParen),
            ],
        ));
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::CascadeExpr,
            vec![
                SyntaxElement::Node(dummy.clone()),
                SyntaxElement::Node(dummy.clone()),
            ],
        ));
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::StructLiteral,
            vec![SyntaxElement::Node(dummy.clone())],
        ));
        assert_eq!(
            lowerer.lower_expr(&SyntaxNode::new(NodeKind::NextExpr, vec![])),
            ast::Expr::Next
        );
        assert_eq!(
            lowerer.lower_expr(&SyntaxNode::new(NodeKind::BreakExpr, vec![])),
            ast::Expr::Break
        );
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::LoopExpr,
            vec![tok(TokenKind::Loop), SyntaxElement::Node(dummy.clone())],
        ));
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::WhileExpr,
            vec![
                tok(TokenKind::While),
                SyntaxElement::Node(dummy.clone()),
                SyntaxElement::Node(dummy.clone()),
            ],
        ));
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::EachExpr,
            vec![
                tok(TokenKind::Each),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Literal,
                    vec![tok(TokenKind::Int {
                        base: izel_lexer::Base::Decimal,
                        empty_int: false,
                    })],
                )),
                tok(TokenKind::In),
                SyntaxElement::Node(dummy.clone()),
            ],
        ));
        let _ = lowerer.lower_variant(&SyntaxNode::new(
            NodeKind::Variant,
            vec![
                tok(TokenKind::Ident),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Field, vec![])),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Field, vec![])),
            ],
        ));
        let _ = lowerer.lower_shape(&SyntaxNode::new(
            NodeKind::ShapeDecl,
            vec![
                tok(TokenKind::Shape),
                tok(TokenKind::Ident),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Field, vec![])),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Field, vec![])),
            ],
        ));
        let _ = lowerer.lower_alias(&SyntaxNode::new(
            NodeKind::TypeAlias,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Attributes,
                vec![],
            ))],
        ));
        let _ = lowerer.lower_type(&SyntaxNode::new(
            NodeKind::Type,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![tok(TokenKind::Star)],
            ))],
        ));
        // Empty DualDecl -> lower_dual returns None (line 47)
        let _ = lowerer.lower_item(&SyntaxNode::new(NodeKind::DualDecl, vec![]));
        // BridgeDecl with unexpected node (line 212)
        let _ = lowerer.lower_bridge(&SyntaxNode::new(
            NodeKind::BridgeDecl,
            vec![SyntaxElement::Node(dummy.clone())],
        ));
        // DualDecl with Attributes (line 400)
        let _ = lowerer.lower_dual(&SyntaxNode::new(
            NodeKind::DualDecl,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Attributes,
                vec![],
            ))],
        ));
        // ScrollDecl and ShapeDecl with Attributes (lines 1697, 1751)
        let _ = lowerer.lower_scroll(&SyntaxNode::new(
            NodeKind::ScrollDecl,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Attributes,
                vec![],
            ))],
        ));
        let _ = lowerer.lower_shape(&SyntaxNode::new(
            NodeKind::ShapeDecl,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Attributes,
                vec![],
            ))],
        ));
        // lower_pattern with nested NodeKind::Pattern in Or and Variant (lines 929, 943)
        let pat_inner = SyntaxElement::Node(SyntaxNode::new(
            NodeKind::Pattern,
            vec![tok(TokenKind::Ident)],
        ));
        let _ = lowerer.lower_pattern(&SyntaxNode::new(
            NodeKind::Pattern,
            vec![tok(TokenKind::Bar), pat_inner.clone()],
        ));
        let _ = lowerer.lower_pattern(&SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                tok(TokenKind::Ident),
                tok(TokenKind::OpenParen),
                pat_inner,
                tok(TokenKind::CloseParen),
            ],
        ));
        // CallExpr with GenericArgs child (line 1204)
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::CallExpr,
            vec![
                SyntaxElement::Node(dummy.clone()),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::GenericArgs, vec![])),
            ],
        ));
        // BranchExpr with Node guard before FatArrow (lines 1558, 1565)
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::BranchExpr,
            vec![
                SyntaxElement::Node(dummy.clone()),
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Pattern,
                    vec![tok(TokenKind::Ident)],
                )),
                SyntaxElement::Node(dummy.clone()),
                tok(TokenKind::FatArrow),
                SyntaxElement::Node(dummy.clone()),
            ],
        ));
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::BranchExpr,
            vec![
                SyntaxElement::Node(dummy.clone()),
                SyntaxElement::Node(dummy.clone()),
                tok(TokenKind::FatArrow),
                tok(TokenKind::Comma),
            ],
        ));
        let _ = lowerer.lower_type(&SyntaxNode::new(
            NodeKind::Type,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::PathExpr,
                vec![],
            ))],
        ));
        let _ = lowerer.lower_weave(&SyntaxNode::new(
            NodeKind::WeaveDecl,
            vec![
                tok(TokenKind::Ident),
                tok(TokenKind::Colon),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Type, vec![tok(TokenKind::Ident)])),
            ],
        ));
        let _ = lowerer.lower_expr(&SyntaxNode::new(
            NodeKind::CascadeExpr,
            vec![tok(TokenKind::Bang), SyntaxElement::Node(dummy.clone())],
        ));
        let _ = lowerer.lower_pattern(&SyntaxNode::new(
            NodeKind::Pattern,
            vec![SyntaxElement::Node(dummy.clone()), tok(TokenKind::Bar)],
        ));
        let _ = lowerer.lower_pattern(&SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                SyntaxElement::Node(dummy.clone()),
                tok(TokenKind::OpenParen),
                SyntaxElement::Node(dummy.clone()),
                tok(TokenKind::CloseParen),
            ],
        ));
        let tok_nonempty = SyntaxElement::Token(izel_lexer::Token {
            kind: TokenKind::Ident,
            span: Span::new(
                izel_span::BytePos(0),
                izel_span::BytePos(1),
                izel_span::SourceId(0),
            ),
        });
        let _ = lowerer.lower_weave(&SyntaxNode::new(
            NodeKind::WeaveDecl,
            vec![
                tok_nonempty,
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Type, vec![tok(TokenKind::Ident)])),
            ],
        ));
        // WeaveDecl with Type node when found_colon is false and name is already non-empty (line 1810)
        let _ = lowerer.lower_weave(&SyntaxNode::new(
            NodeKind::WeaveDecl,
            vec![
                tok(TokenKind::Ident),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Type, vec![tok(TokenKind::Ident)])),
            ],
        ));
        let _ = lowerer.lower_attributes(&SyntaxNode::new(
            NodeKind::Attributes,
            vec![SyntaxElement::Node(dummy)],
        ));

        let mut subst = std::collections::HashMap::new();
        subst.insert("N".to_string(), ast::Expr::Literal(ast::Literal::Int(1)));
        let idx_expr = ast::Expr::Index(
            Box::new(ast::Expr::Ident(
                "arr".to_string(),
                izel_span::Span::dummy(),
            )),
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
        );
        let lowered_idx = lowerer.substitute_expr(&idx_expr, &subst);
        assert!(matches!(lowered_idx, ast::Expr::Index(_, _)));
    }

    #[test]
    fn test_v0292_ast_lower_radices_char_escapes_and_struct_patterns() {
        let src = r#"
shape Pair { a: int, b: int }

forge demo(p: Pair) -> int {
    let h = 0x1A
    let b = 0b1010
    let o = 0o77
    let c1 = '\n'
    let c2 = '\r'
    let c3 = '\t'
    let c4 = '\0'
    let c5 = '\\'
    let c6 = '\''
    let c7 = '\"'
    branch h {
        0x1A => 1,
        0b1010 => 2,
        0o77 => 3,
        _ => 0,
    }
    branch p {
        Pair { a, b: 1 } => give a + b + o + c1 + c2 + c3 + c4 + c5 + c6 + c7,
        _ => give 0,
    }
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
        let module = Lowerer::new(src).lower_module(&cst);
        assert!(module.items.len() >= 2);
    }

    #[test]
    fn test_v0292_ast_lower_struct_pattern_or_and_macro_loop() {
        let src = r#"
shape Pt { x: i32, y: i32 }
macro rep(body) {
    loop {
        body
        break
    }
}
forge main(p: Pt) -> i32 {
    when p {
        Pt { x, y: z } => give x + z,
    }
    let n = 2
    when n {
        1 | 2 | 3 => give 1,
        _ => give 0,
    }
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
        let lowerer = Lowerer::new(src);
        let module = lowerer.lower_module(&cst);
        assert!(module.items.len() >= 3);
    }

    #[test]
    fn test_ast_lower_struct_pattern_shorthand_nested_or_and_loop_subst() {
        let src = "Pt { x, y: yy, z }";
        let pat_node = parse_pattern_node(src);
        let lowerer = Lowerer::new(src);
        let pat = lowerer.lower_pattern(&pat_node);
        assert!(matches!(pat, ast::Pattern::Struct { .. }));

        let or_src = "1 | 2 | 3";
        let or_node = parse_pattern_node(or_src);
        let or_lowerer = Lowerer::new(or_src);
        let or_pat = or_lowerer.lower_pattern(&or_node);
        assert!(matches!(or_pat, ast::Pattern::Or(_)));

        let mut subst = std::collections::HashMap::new();
        subst.insert("x".to_string(), ast::Expr::Literal(ast::Literal::Int(1)));
        let loop_expr = ast::Expr::Loop(ast::Block {
            stmts: vec![],
            expr: None,
            span: Span::new(BytePos(0), BytePos(0), SourceId(0)),
        });
        let res = lowerer.substitute_expr(&loop_expr, &subst);
        assert!(matches!(res, ast::Expr::Loop(_)));
    }

    #[test]
    fn test_v0301_ast_lower_depth_guards_empty_nodes_and_struct_pat() {
        let lowerer = Lowerer::new("Point { a, b }");

        // Empty CST nodes hit defensive first-child guards
        for kind in [
            NodeKind::CallExpr,
            NodeKind::MemberExpr,
            NodeKind::StructLiteral,
        ] {
            let empty = SyntaxNode {
                kind,
                children: vec![],
            };
            let _ = lowerer.lower_expr(&empty);
        }

        // Struct pattern with shorthand fields via real parser
        let pat_node = parse_pattern_node("Point { a, b }");
        let pat = lowerer.lower_pattern(&pat_node);
        assert!(matches!(pat, ast::Pattern::Struct { .. }));

        // MAX_LOWER_DEPTH guards across block, type, pattern, expr, and substitute_expr
        let dummy_node = SyntaxNode {
            kind: NodeKind::Block,
            children: vec![],
        };
        let dummy_expr = ast::Expr::Literal(ast::Literal::Int(1));
        let subst = std::collections::HashMap::new();
        lowerer.depth.set(MAX_LOWER_DEPTH);
        let _ = lowerer.lower_module(&dummy_node);
        lowerer.depth.set(MAX_LOWER_DEPTH);
        let _ = lowerer.lower_type(&dummy_node);
        lowerer.depth.set(MAX_LOWER_DEPTH);
        let _ = lowerer.lower_pattern(&dummy_node);
        lowerer.depth.set(MAX_LOWER_DEPTH);
        let _ = lowerer.lower_expr(&dummy_node);
        lowerer.depth.set(MAX_LOWER_DEPTH);
        let _ = lowerer.substitute_expr(&dummy_expr, &subst);
        lowerer.depth.set(0);
    }

    #[test]
    fn lowers_here_macro_with_line_count() {
        let src = "forge main() {\n    let loc = here!()\n}\n";
        let tokens = tokenize(src);
        let cst = Parser::new(tokens, src.to_string()).parse_source_file();
        let ast = Lowerer::new(src).lower_module(&cst);
        assert_eq!(ast.items.len(), 1);
    }

    #[test]
    fn ast_lower_edge_branches_depth_and_patterns() {
        let lower_src = |src: &str| {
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
            let mut parser = izel_parser::Parser::new(toks, src.to_string());
            let cst = parser.parse_source_file();
            let lowerer = Lowerer::new(src);
            lowerer.lower_module(&cst)
        };

        // MAX_LOWER_DEPTH guard on lower_item
        let dummy = SyntaxNode::new(NodeKind::SourceFile, vec![]);
        let lowerer = Lowerer::new("");
        lowerer.depth.set(MAX_LOWER_DEPTH);
        assert!(lowerer.lower_item(&dummy).is_empty());

        // Exercise optional/path/pointer types in params/impls, struct patterns with shorthand & rest, comments in expressions
        let _ = lower_src(
            r#"
            forge f(self, a: ?i64, b: mod::Ty) -> i64 {
                let x = 1; // trailing comment
                match x {
                    Point { a, b: 2, ..rest } => 1,
                    _ => 0,
                }
            }
            impl *i64 {
                forge m() {}
            }
            impl ?i64 {
                forge m() {}
            }
            "#,
        );

        // Cover struct pattern shorthand & field:pat in `branch`, weave with pointer/optional/path supertraits,
        // impl on PathExpr, comment in named arg, default param without expr, macro/attribute/static edge CSTs.
        let _ = lower_src(
            r#"
            weave W : *i64 + ?i64 {
                forge w(self) -> i64;
            }
            impl a::B {
                forge m() {}
            }
            forge g(x: i64 = ) -> i64 {
                let _ = f(a /~ c ~/ : 1);
                branch x {
                    Point { a, b, c: 2 } => a,
                    [..rest, last] => last,
                    _ => 0,
                }
            }
            "#,
        );
    }

    #[test]
    fn test_v0302_ast_lower_unit_100_percent_coverage() {
        let lower_src = |src: &str| {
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
            let mut parser = izel_parser::Parser::new(toks, src.to_string());
            let cst = parser.parse_source_file();
            let lowerer = Lowerer::new(src);
            lowerer.lower_module(&cst)
        };
        let _ = lower_src(
            r#"
            @invariant(x >= 0)
            @doc("box")
            shape Box<T> {
                x: T,
                y: [i32],
            }

            @requires(n > 0)
            @ensures(result >= 0)
            flow forge compute<T>(n: i64, arr: [i64]) -> i64 {
                let ~a: i64 = 10;
                a = 20;
                a += 1;
                a -= 1;
                a *= 2;
                a /= 2;
                a %= 3;
                let f: f64 = 3.14;
                let c: i64 = 'a';
                let b1 = (10 - 2) * 3 / 2 % 5;
                let b2 = (1 & 3) | (2 ^ 4) << 1 >> 1;
                let b3 = (1 == 1) && (1 != 2) && (1 <= 2) && (2 >= 1);
                let u1 = -a;
                let u2 = &a;
                let u3 = &~a;
                let u4 = *u2;
                let u5 = tide a;
                let idx = arr[0];
                let pt = Point { x: 1, y: 2 };
                while a > 0 {
                    a -= 1;
                }
                each item in arr {
                    a += item;
                }
                branch pt {
                    Point { x, y } => x + y,
                    Point { x: px, y: py } => px + py,
                }
            }

            macro id(v) { v }
            forge use_macro() -> i64 {
                id!(42)
            }
            "#,
        );
    }

    #[test]
    fn wave6_ast_lower_remaining_branches() {
        use izel_lexer::{Token, TokenKind};
        use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
        use izel_span::{BytePos, SourceId, Span};

        let src = "Shape a b c self x y";
        let sp = |lo: u32, hi: u32| Span {
            source_id: SourceId(0),
            lo: BytePos(lo),
            hi: BytePos(hi),
        };
        let tok = |kind: TokenKind, lo: u32, hi: u32| {
            SyntaxElement::Token(Token {
                kind,
                span: sp(lo, hi),
            })
        };
        let lowerer = Lowerer::new(src);

        // Struct pattern with shorthand `a`, shorthand `b` followed by `c: _`, and trailing shorthand `a` before `}`
        let inner_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![tok(TokenKind::Ident, 6, 7)],
        };
        let struct_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                tok(TokenKind::Ident, 0, 5),
                tok(TokenKind::OpenBrace, 5, 6),
                tok(TokenKind::Ident, 6, 7),
                tok(TokenKind::Ident, 8, 9),
                SyntaxElement::Node(inner_pat),
                tok(TokenKind::Ident, 10, 11),
                tok(TokenKind::CloseBrace, 11, 12),
            ],
        };
        let lowered_pat = lowerer.lower_pattern(&struct_pat);
        assert!(matches!(lowered_pat, ast::Pattern::Struct { .. }));

        // Param with `self` token (L514 T)
        let self_param = SyntaxNode {
            kind: NodeKind::Param,
            children: vec![tok(TokenKind::SelfKw, 12, 16)],
        };
        let p = lowerer.lower_param(&self_param);
        assert_eq!(p.name, "self");

        // BindExpr with extra Ident outside `|...|` and extra Node after body (L1751 F, L1756 F)
        let bind_node = SyntaxNode {
            kind: NodeKind::BindExpr,
            children: vec![
                tok(TokenKind::Ident, 6, 7),
                tok(TokenKind::Bar, 0, 1),
                tok(TokenKind::Ident, 8, 9),
                tok(TokenKind::Bar, 1, 2),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Literal,
                    children: vec![],
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Literal,
                    children: vec![],
                }),
            ],
        };
        let _ = lowerer.lower_expr(&bind_node);

        // BranchExpr with no child nodes (L1770 F)
        let empty_branch = SyntaxNode {
            kind: NodeKind::BranchExpr,
            children: vec![tok(TokenKind::Ident, 6, 7)],
        };
        let _ = lowerer.lower_expr(&empty_branch);

        // Attribute node with nested Attributes/Attribute children (L2288 F)
        let nested_attr = SyntaxNode {
            kind: NodeKind::Attribute,
            children: vec![
                tok(TokenKind::Ident, 0, 5),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Attributes,
                    children: vec![],
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Attribute,
                    children: vec![],
                }),
            ],
        };
        let _ = lowerer.lower_attribute(&nested_attr);

        // MacroCall with two Idents and a non-Arg Node (L2339 F, L2343 F)
        let macro_node = SyntaxNode {
            kind: NodeKind::MacroCall,
            children: vec![
                tok(TokenKind::Ident, 0, 5),
                tok(TokenKind::Ident, 6, 7),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Block,
                    children: vec![],
                }),
            ],
        };
        let _ = lowerer.lower_macro_call(&macro_node);
    }

    #[test]
    fn wave7_ast_lower_synthetic_cst_branches() {
        use izel_lexer::{Token, TokenKind};
        use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
        use izel_span::{BytePos, SourceId, Span};

        let src = "macro m(a, b) {} forge f(self, x: i64 = ) -> i64 {} shape S {} scroll E {} ward W {} const C: i64 = ; [..x] S { a: 1 }";
        let mk_tok = |kind: TokenKind, lo: u32, hi: u32| {
            SyntaxElement::Token(Token::new(
                kind,
                Span::new(BytePos(lo), BytePos(hi), SourceId(0)),
            ))
        };
        let dummy_lit = SyntaxElement::Node(SyntaxNode::new(NodeKind::Literal, vec![]));
        let lowerer = Lowerer::new(src);

        // MacroDecl: extra Ident when name already set (L168 F) & Ident when !expect_param (L180 F)
        let mac = SyntaxNode::new(
            NodeKind::MacroDecl,
            vec![
                mk_tok(TokenKind::Macro, 0, 5),
                mk_tok(TokenKind::Ident, 6, 7),
                mk_tok(TokenKind::Ident, 8, 9),
                mk_tok(TokenKind::OpenParen, 7, 8),
                mk_tok(TokenKind::Ident, 8, 9),
                mk_tok(TokenKind::Ident, 11, 12),
            ],
        );
        let _ = lowerer.lower_item(&mac);

        // ForgeDecl: node kind in excluded set (L280 F)
        let frg = SyntaxNode::new(
            NodeKind::ForgeDecl,
            vec![
                mk_tok(TokenKind::Ident, 23, 24),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Attributes, vec![])),
            ],
        );
        let _ = lowerer.lower_item(&frg);

        // ShapeDecl: non-Field node child (L341 F)
        let shp = SyntaxNode::new(
            NodeKind::ShapeDecl,
            vec![mk_tok(TokenKind::Ident, 58, 59), dummy_lit.clone()],
        );
        let _ = lowerer.lower_item(&shp);

        // Param: SelfKw (L514 T) and Equal with no trailing node (L532 F)
        let par_self = SyntaxNode::new(
            NodeKind::Param,
            vec![
                mk_tok(TokenKind::SelfKw, 25, 29),
                mk_tok(TokenKind::Equal, 40, 41),
            ],
        );
        let _ = lowerer.lower_param(&par_self);

        // Type: generic args present but empty name (L858 F)
        let ty_empty = SyntaxNode::new(
            NodeKind::Type,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::GenericArgs,
                vec![SyntaxElement::Node(SyntaxNode::new(NodeKind::Type, vec![]))],
            ))],
        );
        let _ = lowerer.lower_type(&ty_empty);

        // Pattern: SlicePattern with non-ident after DotDot (L1016 F) and non-Pattern node (L1024 F)
        let slice_pat = SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                mk_tok(TokenKind::OpenBracket, 102, 103),
                mk_tok(TokenKind::DotDot, 103, 105),
                mk_tok(TokenKind::Semicolon, 100, 101),
                dummy_lit.clone(),
                mk_tok(TokenKind::CloseBracket, 106, 107),
            ],
        );
        let _ = lowerer.lower_pattern(&slice_pat);

        // Pattern: StructPattern with Pattern node before braces (L1083 F1) and non-Pattern inside braces (L1083 F2)
        let struct_pat = SyntaxNode::new(
            NodeKind::Pattern,
            vec![
                mk_tok(TokenKind::Ident, 108, 109),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Pattern, vec![])),
                mk_tok(TokenKind::OpenBrace, 110, 111),
                dummy_lit.clone(),
                mk_tok(TokenKind::CloseBrace, 116, 117),
            ],
        );
        let _ = lowerer.lower_pattern(&struct_pat);

        // CascadeExpr: Node before Or token (L1336 F)
        let cas = SyntaxNode::new(NodeKind::CascadeExpr, vec![dummy_lit.clone()]);
        let _ = lowerer.lower_expr(&cas);

        // CallExpr on empty MemberExpr (L1385 F & L1403)
        let call_empty_mem = SyntaxNode::new(
            NodeKind::CallExpr,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::MemberExpr,
                vec![],
            ))],
        );
        let _ = lowerer.lower_expr(&call_empty_mem);

        // ZoneExpr & SeekExpr with non-Block node (L1696 F, L1717 F)
        let zn = SyntaxNode::new(NodeKind::ZoneExpr, vec![dummy_lit.clone()]);
        let _ = lowerer.lower_expr(&zn);
        let sk = SyntaxNode::new(NodeKind::SeekExpr, vec![dummy_lit.clone()]);
        let _ = lowerer.lower_expr(&sk);

        // ScrollDecl with non-Variant node (L1964 F) & Variant with non-Field node (L1987 F)
        let scr = SyntaxNode::new(
            NodeKind::ScrollDecl,
            vec![mk_tok(TokenKind::Ident, 70, 71), dummy_lit.clone()],
        );
        let _ = lowerer.lower_item(&scr);
        let var = SyntaxNode::new(
            NodeKind::Variant,
            vec![mk_tok(TokenKind::Ident, 70, 71), dummy_lit.clone()],
        );
        let _ = lowerer.lower_variant(&var);

        // WardDecl: extra Ident before body (L2065 F2), Ident inside body (L2065 F1), GenericParams inside body (L2073 F)
        let wrd = SyntaxNode::new(
            NodeKind::WardDecl,
            vec![
                mk_tok(TokenKind::Ident, 80, 81),
                mk_tok(TokenKind::Ident, 80, 81),
                mk_tok(TokenKind::OpenBrace, 82, 83),
                mk_tok(TokenKind::Ident, 80, 81),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::GenericParams, vec![])),
                mk_tok(TokenKind::CloseBrace, 83, 84),
            ],
        );
        let _ = lowerer.lower_item(&wrd);

        // ConstDecl: Node when !expect_type && !expect_value (L2569 F)
        let cst = SyntaxNode::new(NodeKind::StaticDecl, vec![dummy_lit]);
        let _ = lowerer.lower_static(&cst);
    }

    #[test]
    fn wave8_unit_ast_lower_closure() {
        use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
        use izel_span::{BytePos, SourceId, Span};

        let cases = [
            // Block ending with comment before }, given with else, impl on slice/optional/empty
            "forge f(self) -> i64 { let x = 1; given x > 0 { 1 } else { 2 } // trailing\n }",
            "impl [i64] { forge len(self) -> i64 { give 0 } }",
            "impl ?i64 { forge ok(self) -> i64 { give 0 } }",
            "impl {}",
            // Call on .new() where receiver is not Witness (L1397/1399 F)
            "forge g() -> i64 { Foo.new(); give 0 }",
            // Macro decl with extra ident/block
            "macro m(a) { a }",
            // Scroll with variant + extra item
            "scroll S { A, B }",
            // Weave with body
            "weave W { forge m(self) -> i64 }",
        ];
        for src in cases {
            let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lexer.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            let root = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
            let _ = Lowerer::new(src).lower_module(&root);
        }

        // Synthetic CST nodes for defensive lowering guards
        let syn_src = "m a b";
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
        let dummy_node = |kind, children| SyntaxElement::Node(SyntaxNode::new(kind, children));
        let syn_root = SyntaxNode::new(
            NodeKind::SourceFile,
            vec![
                // MacroDecl with non-Block node child (L192 F, L195) and ident without saw_macro_keyword (L168 F)
                dummy_node(
                    NodeKind::MacroDecl,
                    vec![
                        tok(TokenKind::Ident, 0, 1),
                        tok(TokenKind::Macro, 0, 0),
                        tok(TokenKind::Ident, 0, 1),
                        dummy_node(NodeKind::Ident, vec![]),
                    ],
                ),
                // ForgeDecl with Effect node (L280 F)
                dummy_node(
                    NodeKind::ForgeDecl,
                    vec![
                        tok(TokenKind::Ident, 0, 1),
                        dummy_node(NodeKind::Effect, vec![]),
                    ],
                ),
                // ShapeDecl with non-Field node (L341 F) + GenericParam with non-Token child (L477 F)
                dummy_node(
                    NodeKind::ShapeDecl,
                    vec![
                        tok(TokenKind::Ident, 0, 1),
                        dummy_node(
                            NodeKind::GenericParams,
                            vec![dummy_node(
                                NodeKind::GenericParam,
                                vec![dummy_node(NodeKind::Ident, vec![])],
                            )],
                        ),
                        dummy_node(NodeKind::Ident, vec![]),
                    ],
                ),
                // ScrollDecl with non-Variant node (L1964 F)
                dummy_node(
                    NodeKind::ScrollDecl,
                    vec![
                        tok(TokenKind::Ident, 0, 1),
                        dummy_node(NodeKind::Ident, vec![]),
                    ],
                ),
                // WeaveDecl with Ident and Type after OpenBrace (in_body == true -> L2065/2073 F)
                dummy_node(
                    NodeKind::WeaveDecl,
                    vec![
                        tok(TokenKind::OpenBrace, 0, 0),
                        tok(TokenKind::Ident, 0, 1),
                        dummy_node(NodeKind::Type, vec![]),
                    ],
                ),
                // Attribute containing nested Attribute node (L2288 F)
                dummy_node(
                    NodeKind::ForgeDecl,
                    vec![
                        dummy_node(
                            NodeKind::Attributes,
                            vec![dummy_node(
                                NodeKind::Attribute,
                                vec![
                                    tok(TokenKind::Ident, 0, 1),
                                    dummy_node(NodeKind::Attribute, vec![]),
                                    dummy_node(NodeKind::Attributes, vec![]),
                                ],
                            )],
                        ),
                        tok(TokenKind::Ident, 0, 1),
                        // Type with nested PathExpr returning Type::Path (L836/840 F) + GenericArgs with empty name (L858 F)
                        dummy_node(
                            NodeKind::Type,
                            vec![
                                dummy_node(
                                    NodeKind::PathExpr,
                                    vec![tok(TokenKind::Ident, 0, 1), tok(TokenKind::Ident, 2, 3)],
                                ),
                                dummy_node(
                                    NodeKind::GenericArgs,
                                    vec![dummy_node(NodeKind::GenericArg, vec![])],
                                ),
                            ],
                        ),
                        dummy_node(
                            NodeKind::Block,
                            vec![
                                // BinaryExpr with unknown op token (L1316)
                                dummy_node(
                                    NodeKind::BinaryExpr,
                                    vec![
                                        dummy_node(NodeKind::Literal, vec![]),
                                        tok(TokenKind::Comma, 0, 0),
                                        dummy_node(NodeKind::Literal, vec![]),
                                    ],
                                ),
                                // CascadeExpr with >3 children and Node before Or (L1336 F)
                                dummy_node(
                                    NodeKind::CascadeExpr,
                                    vec![
                                        dummy_node(NodeKind::Literal, vec![]),
                                        dummy_node(NodeKind::Literal, vec![]),
                                        tok(TokenKind::Or, 0, 0),
                                        dummy_node(NodeKind::Literal, vec![]),
                                    ],
                                ),
                                // PathExpr with non-GenericArgs node (L1490/1491)
                                dummy_node(
                                    NodeKind::PathExpr,
                                    vec![
                                        tok(TokenKind::Ident, 0, 1),
                                        dummy_node(NodeKind::Literal, vec![]),
                                    ],
                                ),
                                // StructLiteral with Colon (state=2) and no current_field (L1670 F)
                                dummy_node(
                                    NodeKind::StructLiteral,
                                    vec![
                                        tok(TokenKind::OpenBrace, 0, 0),
                                        tok(TokenKind::Colon, 0, 0),
                                        dummy_node(NodeKind::Literal, vec![]),
                                    ],
                                ),
                            ],
                        ),
                    ],
                ),
            ],
        );
        let _ = Lowerer::new(syn_src).lower_module(&syn_root);

        // Wave 9: L514 SelfKw param, L858 generic args with empty name, L2065 ShapeDecl with 2 Idents before `{`
        let w9_src = "self S T i64";
        let w9_root = SyntaxNode::new(
            NodeKind::SourceFile,
            vec![
                // Param with SelfKw (L514 T)
                dummy_node(
                    NodeKind::ForgeDecl,
                    vec![
                        tok(TokenKind::Forge, 0, 0),
                        tok(TokenKind::Ident, 5, 6),
                        dummy_node(NodeKind::ParamPart, vec![tok(TokenKind::SelfKw, 0, 4)]),
                        // Type with generic args but no name (L858 F)
                        dummy_node(
                            NodeKind::Type,
                            vec![dummy_node(
                                NodeKind::GenericArgs,
                                vec![dummy_node(
                                    NodeKind::Type,
                                    vec![tok(TokenKind::Ident, 9, 12)],
                                )],
                            )],
                        ),
                        dummy_node(NodeKind::Block, vec![]),
                    ],
                ),
                // ShapeDecl with two Idents before OpenBrace (L2065 F on second Ident)
                dummy_node(
                    NodeKind::ShapeDecl,
                    vec![
                        tok(TokenKind::Ident, 5, 6),
                        tok(TokenKind::Ident, 7, 8),
                        tok(TokenKind::OpenBrace, 0, 0),
                    ],
                ),
            ],
        );
        let _ = Lowerer::new(w9_src).lower_module(&w9_root);
    }

    #[test]
    fn wave10_ast_lower_unit_branches() {
        let src = "forge f(a: i64) -> i64 { a.other(); 1 // trailing comment
}
weave W Extra {}";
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
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let _ = Lowerer::new(src).lower_module(&cst);

        let sp = |lo: u32, hi: u32| izel_span::Span {
            source_id: izel_span::SourceId(0),
            lo: izel_span::BytePos(lo),
            hi: izel_span::BytePos(hi),
        };
        let tok = |kind: TokenKind, lo: u32, hi: u32| {
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: sp(lo, hi),
            })
        };
        let weave = SyntaxNode::new(
            NodeKind::WeaveDecl,
            vec![
                tok(TokenKind::Ident, 0, 1),
                tok(TokenKind::Ident, 2, 3),
                tok(TokenKind::OpenBrace, 4, 5),
            ],
        );
        let root = SyntaxNode::new(NodeKind::SourceFile, vec![SyntaxElement::Node(weave)]);
        let _ = Lowerer::new("a b {}").lower_module(&root);

        // L608 F: block with trailing comment
        let src_c = "forge f() -> i32 { 1 // trailing\n}";
        let mut lex_c = izel_lexer::Lexer::new(src_c, izel_span::SourceId(0));
        let mut toks_c = Vec::new();
        loop {
            let t = lex_c.next_token();
            let eof = t.kind == TokenKind::Eof;
            toks_c.push(t);
            if eof {
                break;
            }
        }
        let cst_c = izel_parser::Parser::new(toks_c, src_c.to_string()).parse_source_file();
        let _ = Lowerer::new(src_c).lower_module(&cst_c);

        // L826 F & L848 F: Type node with GenericArgs and no name, plus PathExpr child
        let ga = SyntaxNode::new(
            NodeKind::GenericArgs,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::GenericArg,
                vec![SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Type,
                    vec![tok(TokenKind::Ident, 0, 3)],
                ))],
            ))],
        );
        let ty_anon = SyntaxNode::new(NodeKind::Type, vec![SyntaxElement::Node(ga)]);
        let _ = Lowerer::new("i32").lower_type(&ty_anon);

        let path_node = SyntaxNode::new(
            NodeKind::PathExpr,
            vec![
                tok(TokenKind::Ident, 0, 1),
                tok(TokenKind::DoubleColon, 1, 3),
                tok(TokenKind::Ident, 3, 4),
            ],
        );
        let ty_path = SyntaxNode::new(NodeKind::Type, vec![SyntaxElement::Node(path_node)]);
        let _ = Lowerer::new("a::b").lower_type(&ty_path);
    }

    #[test]
    fn test_w11d_lower_type_unexpected_child_and_generic_only() {
        let err_child = SyntaxNode::new(NodeKind::Error, vec![]);
        let ty_with_err = SyntaxNode::new(NodeKind::Type, vec![SyntaxElement::Node(err_child)]);
        assert_eq!(
            Lowerer::new("").lower_type(&ty_with_err),
            ast::Type::Prim("Error".to_string())
        );

        let gen_args = SyntaxNode::new(
            NodeKind::GenericArgs,
            vec![SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Type,
                vec![SyntaxElement::Token(Token::new(
                    TokenKind::Ident,
                    izel_span::Span::new(
                        izel_span::BytePos(0),
                        izel_span::BytePos(3),
                        izel_span::SourceId(0),
                    ),
                ))],
            ))],
        );
        let ty_gen_only = SyntaxNode::new(NodeKind::Type, vec![SyntaxElement::Node(gen_args)]);
        assert_eq!(
            Lowerer::new("i32").lower_type(&ty_gen_only),
            ast::Type::Prim("Error".to_string())
        );

        let dummy_span = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(2),
            izel_span::SourceId(0),
        );
        // L791: PointerType with AmpersandTilde token
        let ptr_amp_tilde = SyntaxNode::new(
            NodeKind::PointerType,
            vec![
                SyntaxElement::Token(Token::new(TokenKind::AmpersandTilde, dummy_span)),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Type, vec![])),
            ],
        );
        assert!(matches!(
            Lowerer::new("&~").lower_type(&ptr_amp_tilde),
            ast::Type::Pointer(_, true)
        ));

        // L863/L865/L868/L871: UnaryExpr with Bang (cascade) and non-Bang (error)
        let unary_bang = SyntaxNode::new(
            NodeKind::UnaryExpr,
            vec![
                SyntaxElement::Token(Token::new(TokenKind::Bang, dummy_span)),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Type, vec![])),
            ],
        );
        assert!(matches!(
            Lowerer::new("!").lower_type(&unary_bang),
            ast::Type::Cascade(_)
        ));
        let unary_minus = SyntaxNode::new(
            NodeKind::UnaryExpr,
            vec![
                SyntaxElement::Token(Token::new(TokenKind::Minus, dummy_span)),
                SyntaxElement::Node(SyntaxNode::new(NodeKind::Type, vec![])),
            ],
        );
        assert_eq!(Lowerer::new("-").lower_type(&unary_minus), ast::Type::Error);
    }

    #[test]
    fn test_v032_lower_scroll_struct_and_tuple_variants_preserve_names_and_fields() {
        let src = "scroll Geom { Unit, Point(f64, f64), Circle { radius: f64 } }";
        let tokens = tokenize(src);
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let root = parser.parse_source_file();
        let lowerer = Lowerer::new(src);
        let module = lowerer.lower_module(&root);
        assert_eq!(module.items.len(), 1);
        match &module.items[0] {
            ast::Item::Scroll(sc) => {
                assert_eq!(sc.name, "Geom");
                assert_eq!(sc.variants.len(), 3);
                assert_eq!(sc.variants[0].name, "Unit");
                assert!(sc.variants[0].fields.is_none());
                assert_eq!(sc.variants[1].name, "Point");
                let pf = sc.variants[1]
                    .fields
                    .as_ref()
                    .expect("tuple payload fields");
                assert_eq!(pf.len(), 2);
                assert_eq!(pf[0].name, "0");
                assert_eq!(pf[1].name, "1");
                assert_eq!(sc.variants[2].name, "Circle");
                let cf = sc.variants[2]
                    .fields
                    .as_ref()
                    .expect("struct payload fields");
                assert_eq!(cf.len(), 1);
                assert_eq!(cf[0].name, "radius");
            }
            other => panic!("expected scroll, got {:?}", other),
        }

        // Synthetic CST with a second Ident token must keep the first variant name.
        let syn_src = "First Second";
        let syn_node = SyntaxNode {
            kind: NodeKind::Variant,
            children: vec![
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Ident,
                    span: izel_span::Span::new(
                        izel_span::BytePos(0),
                        izel_span::BytePos(5),
                        izel_span::SourceId(0),
                    ),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Ident,
                    span: izel_span::Span::new(
                        izel_span::BytePos(6),
                        izel_span::BytePos(12),
                        izel_span::SourceId(0),
                    ),
                }),
            ],
        };
        let syn_lowerer = Lowerer::new(syn_src);
        assert_eq!(syn_lowerer.lower_variant(&syn_node).name, "First");
    }

    #[test]
    fn test_struct_pattern_orphan_nested_pattern_ignored() {
        let src = "Pt {}";
        let sp = |lo, hi| {
            izel_span::Span::new(
                izel_span::BytePos(lo),
                izel_span::BytePos(hi),
                izel_span::SourceId(0),
            )
        };
        let node = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Ident,
                    span: sp(0, 2),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::OpenBrace,
                    span: sp(3, 4),
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Pattern,
                    children: vec![],
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::CloseBrace,
                    span: sp(4, 5),
                }),
            ],
        };
        let lowerer = Lowerer::new(src);
        let pat = lowerer.lower_pattern(&node);
        assert!(matches!(pat, ast::Pattern::Struct { fields, .. } if fields.is_empty()));
    }

    #[test]
    fn lower_qualified_struct_pattern_skips_wildcard_shorthand() {
        let src = "Mod::Point { _, x, _ }";
        let pat_node = parse_pattern_node(src);
        let pat = Lowerer::new(src).lower_pattern(&pat_node);
        let ast::Pattern::Struct { path, fields } = pat else {
            panic!("expected struct pattern, got: {pat:?}");
        };
        assert!(matches!(path, ast::Type::Prim(n) if n == "Mod::Point"));
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].0, "x");
    }

    #[test]
    fn lower_qualified_tuple_and_unit_variant_patterns() {
        let src_tuple = "Mod::Some(x)";
        let pat_tuple = Lowerer::new(src_tuple).lower_pattern(&parse_pattern_node(src_tuple));
        let ast::Pattern::Variant(vname, args) = pat_tuple else {
            panic!("expected qualified tuple variant, got: {pat_tuple:?}");
        };
        assert_eq!(vname, "Mod::Some");
        assert_eq!(args.len(), 1);
        assert!(matches!(&args[0], ast::Pattern::Ident(n, false, _) if n == "x"));

        let src_unit = "Mod::None";
        let pat_unit = Lowerer::new(src_unit).lower_pattern(&parse_pattern_node(src_unit));
        assert!(
            matches!(pat_unit, ast::Pattern::Variant(ref n, ref a) if n == "Mod::None" && a.is_empty()),
            "expected unit qualified variant Mod::None, got: {pat_unit:?}"
        );

        let src_kw = "flow { type: x, zone }";
        let pat_kw = Lowerer::new(src_kw).lower_pattern(&parse_pattern_node(src_kw));
        let ast::Pattern::Struct { path, fields } = pat_kw else {
            panic!("expected struct pattern with contextual keywords, got: {pat_kw:?}");
        };
        assert!(matches!(path, ast::Type::Prim(n) if n == "flow"));
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].0, "type");
        assert_eq!(fields[1].0, "zone");

        // Contextual keyword simple pattern lowers to Ident, not Wildcard
        let pat_simple_kw = Lowerer::new("type").lower_pattern(&parse_pattern_node("type"));
        assert!(
            matches!(pat_simple_kw, ast::Pattern::Ident(ref n, false, _) if n == "type"),
            "expected Ident(type), got: {pat_simple_kw:?}"
        );

        let sid = izel_span::SourceId(0);
        // Malformed ~ patterns (non-ident or compound tail) must not become pinned Ident
        let bad_tilde_lit = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Tilde,
                    span: Span::new(BytePos(0), BytePos(1), sid),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Int {
                        base: izel_lexer::Base::Decimal,
                        empty_int: false,
                    },
                    span: Span::new(BytePos(1), BytePos(2), sid),
                }),
            ],
        };
        assert!(matches!(
            Lowerer::new("~1").lower_pattern(&bad_tilde_lit),
            ast::Pattern::Wildcard
        ));

        let bad_tilde_tail = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Tilde,
                    span: Span::new(BytePos(0), BytePos(1), sid),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Ident,
                    span: Span::new(BytePos(1), BytePos(2), sid),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::OpenParen,
                    span: Span::new(BytePos(2), BytePos(3), sid),
                }),
            ],
        };
        assert!(matches!(
            Lowerer::new("~a(").lower_pattern(&bad_tilde_tail),
            ast::Pattern::Wildcard
        ));
    }

    #[test]
    fn test_v0510_struct_pattern_shorthand_mut_and_non_ident() {
        let src = "Point { ~x, y }";
        let pat_node = parse_pattern_node(src);
        let lowered_pat = Lowerer::new(src).lower_pattern(&pat_node);
        match lowered_pat {
            ast::Pattern::Struct { fields, .. } => {
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].0, "x");
                assert!(matches!(fields[0].1, ast::Pattern::Ident(ref n, true, _) if n == "x"));
                assert_eq!(fields[1].0, "y");
                assert!(matches!(fields[1].1, ast::Pattern::Ident(ref n, false, _) if n == "y"));
            }
            other => panic!("expected struct pattern, got {other:?}"),
        }

        // Exercise NodeKind::Pattern inside struct braces when pending_field is None and pat is not mut Ident
        let sid = izel_span::SourceId(0);
        let inner_wc = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![SyntaxElement::Token(izel_lexer::Token {
                kind: TokenKind::CloseParen,
                span: Span::new(BytePos(8), BytePos(9), sid),
            })],
        };
        let struct_pat = SyntaxNode {
            kind: NodeKind::Pattern,
            children: vec![
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::Ident,
                    span: Span::new(BytePos(0), BytePos(5), sid),
                }),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::OpenBrace,
                    span: Span::new(BytePos(6), BytePos(7), sid),
                }),
                SyntaxElement::Node(inner_wc),
                SyntaxElement::Token(izel_lexer::Token {
                    kind: TokenKind::CloseBrace,
                    span: Span::new(BytePos(10), BytePos(11), sid),
                }),
            ],
        };
        let lowered = Lowerer::new("Point { ) }").lower_pattern(&struct_pat);
        assert!(matches!(lowered, ast::Pattern::Struct { fields, .. } if fields.is_empty()));
    }

    #[test]
    fn test_v0520_struct_pattern_comma_flushes_shorthand_before_tilde() {
        let src = "Point { x, _, ~y }";
        let pat_node = parse_pattern_node(src);
        let lowered = Lowerer::new(src).lower_pattern(&pat_node);
        match lowered {
            ast::Pattern::Struct { fields, .. } => {
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].0, "x");
                assert!(matches!(fields[0].1, ast::Pattern::Ident(ref n, false, _) if n == "x"));
                assert_eq!(fields[1].0, "y");
                assert!(matches!(fields[1].1, ast::Pattern::Ident(ref n, true, _) if n == "y"));
            }
            other => panic!("expected struct pattern, got {other:?}"),
        }
    }

    #[test]
    fn test_v0520_struct_pattern_wildcard_before_ident_no_comma() {
        let src = "Point { _ b }";
        let pat_node = parse_pattern_node(src);
        let lowered = Lowerer::new(src).lower_pattern(&pat_node);
        assert!(
            matches!(lowered, ast::Pattern::Struct { fields, .. } if fields.len() == 1 && fields[0].0 == "b")
        );
    }

    #[test]
    fn test_v0530_struct_pattern_eof_flush_and_type_path_naming_ident() {
        let src_eof = "Point { x";
        let pat_node = parse_pattern_node(src_eof);
        let lowered = Lowerer::new(src_eof).lower_pattern(&pat_node);
        assert!(
            matches!(lowered, ast::Pattern::Struct { fields, .. } if fields.len() == 1 && fields[0].0 == "x")
        );

        let src_wc = "Point { _";
        let pat_wc = parse_pattern_node(src_wc);
        let lowered_wc = Lowerer::new(src_wc).lower_pattern(&pat_wc);
        assert!(matches!(lowered_wc, ast::Pattern::Struct { fields, .. } if fields.is_empty()));

        let src_ty = "forge f(a: flow::next) -> int { give 0 }";
        let mut lexer = izel_lexer::Lexer::new(src_ty, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if done {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src_ty.to_string()).parse_source_file();
        let module = Lowerer::new(src_ty).lower_module(&cst);
        assert_eq!(module.items.len(), 1);

        // v0.54.0: verify multi-segment qualified type paths + generic args + naming-keyword Prim
        let q_src = "forge q(a: m::flow::next<int>, b: flow, c: Witness) -> int { give 0 }";
        let mut qlex = izel_lexer::Lexer::new(q_src, izel_span::SourceId(0));
        let mut qtoks = Vec::new();
        loop {
            let t = qlex.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            qtoks.push(t);
            if done {
                break;
            }
        }
        let qcst = izel_parser::Parser::new(qtoks, q_src.to_string()).parse_source_file();
        let qmod = Lowerer::new(q_src).lower_module(&qcst);
        if let ast::Item::Forge(f) = &qmod.items[0] {
            assert!(matches!(
                &f.params[0].ty,
                ast::Type::Path(segs, args)
                    if segs == &["m", "flow", "next"] && args.len() == 1
            ));
            assert!(matches!(&f.params[1].ty, ast::Type::Prim(s) if s == "flow"));
        } else {
            panic!("expected Forge");
        }

        // Cover SelfKw expression lowering in unit-test instantiation
        let self_src = "impl Foo { forge me(self) -> Foo { self } }";
        let mut slex = izel_lexer::Lexer::new(self_src, izel_span::SourceId(0));
        let mut stoks = Vec::new();
        loop {
            let t = slex.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            stoks.push(t);
            if done {
                break;
            }
        }
        let scst = izel_parser::Parser::new(stoks, self_src.to_string()).parse_source_file();
        let smod = Lowerer::new(self_src).lower_module(&scst);
        assert_eq!(smod.items.len(), 1);
    }

    #[test]
    fn test_v0550_direct_three_segment_path_expr_type_lowering() {
        let src = "a::b::C";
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
        let mut parser = izel_parser::Parser::new(toks, src.to_string());
        let expr_cst = parser.parse_expr(izel_parser::expr::Precedence::None);
        assert_eq!(expr_cst.kind, NodeKind::PathExpr);
        let lowerer = Lowerer::new(src);
        let lowered = lowerer.lower_type(&expr_cst);
        assert_eq!(
            lowered,
            ast::Type::Path(
                vec!["a".to_string(), "b".to_string(), "C".to_string()],
                vec![]
            )
        );
    }

    #[test]
    fn test_v0580_witness_extra_generic_args_stay_path() {
        let src = "forge f(a: std::Witness<i32, i64>, b: Witness<i32, i64>) -> int { give 0 }";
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
        let lowerer = Lowerer::new(src);
        let module = lowerer.lower_module(&cst);
        let ast::Item::Forge(f) = &module.items[0] else {
            panic!("expected forge");
        };
        assert!(
            matches!(&f.params[0].ty, ast::Type::Path(segs, args) if segs == &["std", "Witness"] && args.len() == 2)
        );
        assert!(
            matches!(&f.params[1].ty, ast::Type::Path(segs, args) if segs == &["Witness"] && args.len() == 2)
        );
    }

    #[test]
    fn test_v0560_qualified_witness_and_nested_generic_args() {
        let src = "forge f(x: std::Witness<i32>, y: Outer<i32>::Inner<bool>, z: std::Witness) {}";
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
        let lowerer = Lowerer::new(src);
        let ast_file = lowerer.lower_module(&cst);
        let ast::Item::Forge(f) = &ast_file.items[0] else {
            panic!("expected forge");
        };
        assert_eq!(
            f.params[0].ty,
            ast::Type::Witness(Box::new(ast::GenericArg::Type(ast::Type::Prim(
                "i32".to_string()
            ))))
        );
        // Direct PathExpr CST node with qualified Witness<i32> and multi-segment GenericArgs
        let src2 = "std::Witness<i32> Outer<i32>::Inner<bool>";
        let mk_tok = |s: &str, kind: izel_lexer::TokenKind| {
            let lo = src2.find(s).unwrap() as u32;
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: izel_span::Span::new(
                    izel_span::BytePos(lo),
                    izel_span::BytePos(lo + s.len() as u32),
                    izel_span::SourceId(0),
                ),
            })
        };
        let i32_node = SyntaxElement::Node(SyntaxNode {
            kind: NodeKind::GenericArg,
            children: vec![SyntaxElement::Node(SyntaxNode {
                kind: NodeKind::Type,
                children: vec![mk_tok("i32", izel_lexer::TokenKind::Ident)],
            })],
        });
        let bool_node = SyntaxElement::Node(SyntaxNode {
            kind: NodeKind::GenericArg,
            children: vec![SyntaxElement::Node(SyntaxNode {
                kind: NodeKind::Type,
                children: vec![mk_tok("bool", izel_lexer::TokenKind::Ident)],
            })],
        });
        let witness_path_expr = SyntaxNode {
            kind: NodeKind::PathExpr,
            children: vec![
                mk_tok("std", izel_lexer::TokenKind::Ident),
                mk_tok("Witness", izel_lexer::TokenKind::Ident),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::GenericArgs,
                    children: vec![i32_node.clone()],
                }),
            ],
        };
        let lowerer2 = Lowerer::new(src2);
        assert_eq!(
            lowerer2.lower_type(&witness_path_expr),
            ast::Type::Witness(Box::new(ast::GenericArg::Type(ast::Type::Prim(
                "i32".to_string()
            ))))
        );
        let multi_gen_path = SyntaxNode {
            kind: NodeKind::PathExpr,
            children: vec![
                mk_tok("Outer", izel_lexer::TokenKind::Ident),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::GenericArgs,
                    children: vec![i32_node],
                }),
                mk_tok("Inner", izel_lexer::TokenKind::Ident),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::GenericArgs,
                    children: vec![bool_node],
                }),
            ],
        };
        let bare_witness = SyntaxNode {
            kind: NodeKind::PathExpr,
            children: vec![
                mk_tok("std", izel_lexer::TokenKind::Ident),
                mk_tok("Witness", izel_lexer::TokenKind::Ident),
            ],
        };
        assert_eq!(
            lowerer2.lower_type(&bare_witness),
            ast::Type::Path(vec!["std".to_string(), "Witness".to_string()], vec![])
        );
        let bare_witness_type = SyntaxNode {
            kind: NodeKind::Type,
            children: vec![SyntaxElement::Node(bare_witness)],
        };
        assert_eq!(
            lowerer2.lower_type(&bare_witness_type),
            ast::Type::Path(vec!["std".to_string(), "Witness".to_string()], vec![])
        );
        // v0.57.0: Outer<i32>::Witness must NOT be mislowered as ast::Type::Witness(i32)
        let outer_witness_path = SyntaxNode {
            kind: NodeKind::PathExpr,
            children: vec![
                mk_tok("Outer", izel_lexer::TokenKind::Ident),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::GenericArgs,
                    children: vec![SyntaxElement::Node(SyntaxNode {
                        kind: NodeKind::GenericArg,
                        children: vec![SyntaxElement::Node(SyntaxNode {
                            kind: NodeKind::Type,
                            children: vec![mk_tok("i32", izel_lexer::TokenKind::Ident)],
                        })],
                    })],
                }),
                mk_tok("Witness", izel_lexer::TokenKind::Ident),
            ],
        };
        assert_eq!(
            lowerer2.lower_type(&outer_witness_path),
            ast::Type::Path(
                vec!["Outer".to_string(), "Witness".to_string()],
                vec![ast::GenericArg::Type(ast::Type::Prim("i32".to_string()))]
            )
        );
        let outer_witness_type = SyntaxNode {
            kind: NodeKind::Type,
            children: vec![SyntaxElement::Node(outer_witness_path)],
        };
        assert_eq!(
            lowerer2.lower_type(&outer_witness_type),
            ast::Type::Path(
                vec!["Outer".to_string(), "Witness".to_string()],
                vec![ast::GenericArg::Type(ast::Type::Prim("i32".to_string()))]
            )
        );
        // lower_type must extend args when GenericArgs follows a PathExpr child
        let extended_type = SyntaxNode {
            kind: NodeKind::Type,
            children: vec![
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::PathExpr,
                    children: vec![
                        mk_tok("Outer", izel_lexer::TokenKind::Ident),
                        SyntaxElement::Node(SyntaxNode {
                            kind: NodeKind::GenericArgs,
                            children: vec![SyntaxElement::Node(SyntaxNode {
                                kind: NodeKind::GenericArg,
                                children: vec![SyntaxElement::Node(SyntaxNode {
                                    kind: NodeKind::Type,
                                    children: vec![mk_tok("i32", izel_lexer::TokenKind::Ident)],
                                })],
                            })],
                        }),
                        mk_tok("Inner", izel_lexer::TokenKind::Ident),
                    ],
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::GenericArgs,
                    children: vec![SyntaxElement::Node(SyntaxNode {
                        kind: NodeKind::GenericArg,
                        children: vec![SyntaxElement::Node(SyntaxNode {
                            kind: NodeKind::Type,
                            children: vec![mk_tok("bool", izel_lexer::TokenKind::Ident)],
                        })],
                    })],
                }),
            ],
        };
        assert_eq!(
            lowerer2.lower_type(&extended_type),
            ast::Type::Path(
                vec!["Outer".to_string(), "Inner".to_string()],
                vec![
                    ast::GenericArg::Type(ast::Type::Prim("i32".to_string())),
                    ast::GenericArg::Type(ast::Type::Prim("bool".to_string())),
                ]
            )
        );
        assert_eq!(
            lowerer2.lower_type(&multi_gen_path),
            ast::Type::Path(
                vec!["Outer".to_string(), "Inner".to_string()],
                vec![
                    ast::GenericArg::Type(ast::Type::Prim("i32".to_string())),
                    ast::GenericArg::Type(ast::Type::Prim("bool".to_string())),
                ]
            )
        );
    }

    #[test]
    fn test_v0590_outer_generic_args_not_dropped_in_witness() {
        let src = "std Witness i32 i64";
        let mk_tok = |word: &str, kind: izel_lexer::TokenKind| {
            let start = src.find(word).unwrap() as u32;
            SyntaxElement::Token(izel_lexer::Token {
                kind,
                span: Span::new(
                    BytePos(start),
                    BytePos(start + word.len() as u32),
                    SourceId(0),
                ),
            })
        };
        let mk_gen = |ty_word: &str| {
            SyntaxElement::Node(SyntaxNode {
                kind: NodeKind::GenericArgs,
                children: vec![SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::GenericArg,
                    children: vec![SyntaxElement::Node(SyntaxNode {
                        kind: NodeKind::Type,
                        children: vec![mk_tok(ty_word, izel_lexer::TokenKind::Ident)],
                    })],
                })],
            })
        };
        let lowerer = Lowerer::new(src);

        // Case 1: both GenericArgs inside PathExpr: std<i32>::Witness<i64>
        let in_path = SyntaxNode {
            kind: NodeKind::Type,
            children: vec![SyntaxElement::Node(SyntaxNode {
                kind: NodeKind::PathExpr,
                children: vec![
                    mk_tok("std", izel_lexer::TokenKind::Ident),
                    mk_gen("i32"),
                    mk_tok("Witness", izel_lexer::TokenKind::Ident),
                    mk_gen("i64"),
                ],
            })],
        };
        assert_eq!(
            lowerer.lower_type(&in_path),
            ast::Type::Path(
                vec!["std".to_string(), "Witness".to_string()],
                vec![
                    ast::GenericArg::Type(ast::Type::Prim("i32".to_string())),
                    ast::GenericArg::Type(ast::Type::Prim("i64".to_string())),
                ]
            )
        );

        // Case 2: outer GenericArgs in PathExpr + trailing GenericArgs on Type
        let split_path = SyntaxNode {
            kind: NodeKind::Type,
            children: vec![
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::PathExpr,
                    children: vec![
                        mk_tok("std", izel_lexer::TokenKind::Ident),
                        mk_gen("i32"),
                        mk_tok("Witness", izel_lexer::TokenKind::Ident),
                    ],
                }),
                mk_gen("i64"),
            ],
        };
        // Case 3: std<i32>::Witness (args.len() == 1, trailing_args.len() == 0)
        let outer_only_path = SyntaxNode {
            kind: NodeKind::PathExpr,
            children: vec![
                mk_tok("std", izel_lexer::TokenKind::Ident),
                mk_gen("i32"),
                mk_tok("Witness", izel_lexer::TokenKind::Ident),
            ],
        };
        assert_eq!(
            lowerer.lower_type_path(&outer_only_path),
            ast::Type::Path(
                vec!["std".to_string(), "Witness".to_string()],
                vec![ast::GenericArg::Type(ast::Type::Prim("i32".to_string()))]
            )
        );
        let outer_only_type = SyntaxNode {
            kind: NodeKind::Type,
            children: vec![SyntaxElement::Node(outer_only_path)],
        };
        assert_eq!(
            lowerer.lower_type(&outer_only_type),
            ast::Type::Path(
                vec!["std".to_string(), "Witness".to_string()],
                vec![ast::GenericArg::Type(ast::Type::Prim("i32".to_string()))]
            )
        );

        assert_eq!(
            lowerer.lower_type(&split_path),
            ast::Type::Path(
                vec!["std".to_string(), "Witness".to_string()],
                vec![
                    ast::GenericArg::Type(ast::Type::Prim("i32".to_string())),
                    ast::GenericArg::Type(ast::Type::Prim("i64".to_string())),
                ]
            )
        );
    }

    #[test]
    fn test_v0600_cast_lowering_and_substitute() {
        use izel_lexer::Token;
        use izel_span::{BytePos, SourceId};
        let sp = |a: u32, b: u32| Span::new(BytePos(a), BytePos(b), SourceId(0));

        let src = "forge f(x: i32) -> i64 { give x as i64 }";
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
        let module = Lowerer::new(src).lower_module(&cst);
        let ast::Item::Forge(f) = &module.items[0] else {
            panic!("expected forge");
        };
        let body = f.body.as_ref().expect("forge body");
        let has_cast = body.stmts.iter().any(|s| {
            matches!(
                s,
                ast::Stmt::Expr(ast::Expr::Return(inner))
                    if matches!(inner.as_ref(), ast::Expr::Cast(_, ast::Type::Prim(t)) if t == "i64")
            )
        });
        assert!(has_cast, "expected ast::Expr::Cast in lowered body");

        // Synthetic BinaryExpr with Token RHS after `as` hits Token arm.
        let lowerer = Lowerer::new("1 as x");
        let fake_cast = SyntaxNode::new(
            NodeKind::BinaryExpr,
            vec![
                SyntaxElement::Token(Token {
                    kind: TokenKind::Int {
                        base: izel_lexer::Base::Decimal,
                        empty_int: false,
                    },
                    span: sp(0, 1),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::As,
                    span: sp(2, 4),
                }),
                SyntaxElement::Token(Token {
                    kind: TokenKind::Ident,
                    span: sp(5, 6),
                }),
            ],
        );
        assert!(matches!(
            lowerer.lower_expr(&fake_cast),
            ast::Expr::Cast(_, ast::Type::Prim(t)) if t == "x"
        ));

        // Exercise substitute_expr on ast::Expr::Cast
        let cast_expr = ast::Expr::Cast(
            Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
            ast::Type::Prim("i64".to_string()),
        );
        let mut subst = std::collections::HashMap::new();
        subst.insert("x".to_string(), ast::Expr::Literal(ast::Literal::Int(42)));
        let substituted = lowerer.substitute_expr(&cast_expr, &subst);
        assert!(matches!(
            substituted,
            ast::Expr::Cast(inner, ast::Type::Prim(t))
                if matches!(*inner, ast::Expr::Literal(ast::Literal::Int(42))) && t == "i64"
        ));
    }

    #[test]
    fn v0730_byte_str_strips_delimiters() {
        for (src, expected) in [
            (r#"forge main() { let a = b"hello"; }"#, "hello"),
            (r#"forge main() { let a = br"raw\n"; }"#, r#"raw\n"#),
            (
                r##"forge main() { let a = br#"hi "there""#; }"##,
                r#"hi "there""#,
            ),
        ] {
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
            let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
            let m = Lowerer::new(src).lower_module(&cst);
            let ast::Item::Forge(f) = &m.items[0] else {
                panic!("expected forge");
            };
            let body = f.body.as_ref().expect("body");
            let ast::Stmt::Let { init, .. } = &body.stmts[0] else {
                panic!("expected let");
            };
            let init = init.as_ref().expect("init");
            assert!(
                matches!(init, ast::Expr::Literal(ast::Literal::ByteStr(b)) if b == expected.as_bytes()),
                "for {src}, expected {expected:?}, got {init:?}"
            );
        }
    }

    #[test]
    fn test_v0820_lower_char_byte_bytestr_patterns() {
        let src = r##"
forge f(c: i64) -> i64 {
    branch c {
        'a' => 1,
        b'x' => 2,
        b"ok" => 3,
        br#"raw"# => 4,
        _ => 0,
    }
}
"##;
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
        let module = Lowerer::new(src).lower_module(&cst);
        let ast::Item::Forge(f) = &module.items[0] else {
            panic!("expected forge");
        };
        let Some(ast::Expr::Branch { arms, .. }) = f.body.as_ref().unwrap().expr.as_deref() else {
            panic!("expected branch tail expr: {:?}", f.body);
        };
        assert_eq!(
            arms[0].pattern,
            ast::Pattern::Literal(ast::Literal::Int('a' as i128))
        );
        assert_eq!(
            arms[1].pattern,
            ast::Pattern::Literal(ast::Literal::Int('x' as i128))
        );
        assert_eq!(
            arms[2].pattern,
            ast::Pattern::Literal(ast::Literal::ByteStr(b"ok".to_vec()))
        );
        assert_eq!(
            arms[3].pattern,
            ast::Pattern::Literal(ast::Literal::ByteStr(b"raw".to_vec()))
        );
        assert_eq!(arms[4].pattern, ast::Pattern::Wildcard);
    }

    #[test]
    fn v0770_weave_parent_ident_is_lowered() {
        let src = "weave Sub : Base { forge f(); }";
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
        let m = Lowerer::new(src).lower_module(&cst);
        assert_eq!(m.items.len(), 1);
        assert!(matches!(
            &m.items[0],
            ast::Item::Weave(w) if w.name == "Sub" && w.parents.len() == 1
        ));
        let src2 = "weave Child : mod_a::Parent {}";
        let mut lx2 = izel_lexer::Lexer::new(src2, izel_span::SourceId(0));
        let mut toks2 = Vec::new();
        loop {
            let t = lx2.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks2.push(t);
            if eof {
                break;
            }
        }
        let cst2 = izel_parser::Parser::new(toks2, src2.to_string()).parse_source_file();
        let m2 = Lowerer::new(src2).lower_module(&cst2);
        assert!(matches!(
            &m2.items[0],
            ast::Item::Weave(w2) if w2.parents.len() == 1
        ));
        // Also cover WeaveDecl with non-Prim first type node (e.g. PointerType) while name is empty
        let ptr_node = SyntaxNode::new(NodeKind::PointerType, vec![]);
        let weave_node = SyntaxNode::new(NodeKind::WeaveDecl, vec![SyntaxElement::Node(ptr_node)]);
        let w = Lowerer::new("").lower_weave(&weave_node);
        assert!(w.name.is_empty());
    }

    #[test]
    fn v0740_char_and_byte_escape_and_unterminated() {
        let lower_expr = |src: &str| {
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
            Lowerer::new(src).lower_module(&cst)
        };
        let m1 =
            lower_expr("forge main() { let a = '\\x41'; let b = '\\u{42}'; let c = b'\\x43'; }");
        assert_eq!(m1.items.len(), 1);
        let vals: Vec<i128> = match &m1.items[0] {
            ast::Item::Forge(f) => f
                .body
                .as_ref()
                .expect("body")
                .stmts
                .iter()
                .filter_map(|s| match s {
                    ast::Stmt::Let {
                        init: Some(ast::Expr::Literal(ast::Literal::Int(v))),
                        ..
                    } => Some(*v),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        assert_eq!(vals, vec![0x41, 0x42, 0x43]);
        let m2 = lower_expr("forge main() { let a = 'x; let b = b'y; let d = '\\u{42'; }");
        assert_eq!(m2.items.len(), 1);
        let syn_src = "'\\u{41'";
        let syn_lit = izel_parser::cst::SyntaxNode {
            kind: izel_parser::cst::NodeKind::Literal,
            children: vec![izel_parser::cst::SyntaxElement::Token(izel_lexer::Token {
                kind: izel_lexer::TokenKind::Char { terminated: false },
                span: izel_span::Span::new(
                    izel_span::BytePos(0),
                    izel_span::BytePos(syn_src.len() as u32),
                    izel_span::SourceId(0),
                ),
            })],
        };
        assert_eq!(
            Lowerer::new(syn_src).lower_expr(&syn_lit),
            ast::Expr::Literal(ast::Literal::Int('\\' as i128))
        );
    }

    #[test]
    fn test_v0830_decode_byte_str_literal_escapes_and_raw() {
        assert_eq!(
            Lowerer::decode_byte_str_literal(r#"b"a\nb\rc\td\0e\\f\"g\'h\x41\x80\xff""#),
            b"a\nb\rc\td\0e\\f\"g'hA\x80\xff"
        );
        assert_eq!(
            Lowerer::decode_byte_str_literal(r#"b"\xZZ\x4\z\""#),
            b"\\xZZ\\x4\\z\\"
        );
        assert_eq!(Lowerer::decode_byte_str_literal("b\"\\x"), b"\\x");
        assert_eq!(Lowerer::decode_byte_str_literal("b\"\\x4\""), b"\\x4");
        assert_eq!(Lowerer::decode_byte_str_literal("b\"\\z\""), b"\\z");
        assert_eq!(Lowerer::decode_byte_str_literal("b\"\\"), b"\\");
        assert_eq!(
            Lowerer::decode_byte_str_literal(r###"br#"a\n\x41"#"###),
            br#"a\n\x41"#
        );
    }

    #[test]
    fn test_v0950_lower_array_expr_and_error_child() {
        let lower_one = |src: &str| {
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
            let cst = izel_parser::Parser::new(toks, src.to_string())
                .parse_expr(izel_parser::expr::Precedence::None);
            Lowerer::new(src).lower_expr(&cst)
        };
        assert!(matches!(lower_one("[1, 2]"), ast::Expr::Array(v) if v.len() == 2));
        assert!(matches!(lower_one("[]"), ast::Expr::Array(v) if v.is_empty()));
        assert!(matches!(
            lower_one("[1; ]"),
            ast::Expr::Literal(ast::Literal::Nil)
        ));
        assert!(matches!(
            lower_one("[1; 2, 3]"),
            ast::Expr::Literal(ast::Literal::Nil)
        ));
        assert!(matches!(
            lower_one("[1; 4, 5]"),
            ast::Expr::Literal(ast::Literal::Nil)
        ));
        assert!(matches!(lower_one("[0; 4]"), ast::Expr::ArrayRepeat(_, _)));

        // Manual ArrayExpr CST with semicolon and only 1 element (no Error node)
        // to cover `!has_error && elems.len() == 2` false branch on `elems.len() == 2`.
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(1),
            izel_span::SourceId(0),
        );
        let mk_tok = |kind: izel_lexer::TokenKind| {
            izel_parser::cst::SyntaxElement::Token(izel_lexer::Token { kind, span: sp })
        };
        let one_lit = izel_parser::cst::SyntaxNode {
            kind: izel_parser::cst::NodeKind::Literal,
            children: vec![mk_tok(izel_lexer::TokenKind::Int {
                base: izel_lexer::Base::Decimal,
                empty_int: false,
            })],
        };
        let manual_arr = izel_parser::cst::SyntaxNode {
            kind: izel_parser::cst::NodeKind::ArrayExpr,
            children: vec![
                mk_tok(izel_lexer::TokenKind::OpenBracket),
                izel_parser::cst::SyntaxElement::Node(one_lit),
                mk_tok(izel_lexer::TokenKind::Semicolon),
                mk_tok(izel_lexer::TokenKind::CloseBracket),
            ],
        };
        assert!(matches!(
            Lowerer::new("1").lower_expr(&manual_arr),
            ast::Expr::Literal(ast::Literal::Nil)
        ));
    }
    #[test]
    fn test_v01140_struct_literal_shorthand_and_is_op() {
        let src = "forge main() { let a = Point { x, y: 2 }; let b = Point { x: 1, y }; let c = Point { x, }; let d = a is b }";
        let tokens = {
            let mut l = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = l.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            toks
        };
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let file = Lowerer::new(src).lower_module(&cst);
        let dbg = format!("{:?}", file);
        assert!(dbg.contains(r#"("x", Ident("x""#));
        assert!(dbg.contains(r#"("y", Literal(Int(2)))"#));
        assert!(dbg.contains(r#"("y", Ident("y""#));
        assert!(dbg.contains("Binary(Eq,"));

        let src_unclosed = "forge main() { let e = Point { x";
        let tokens2 = {
            let mut l = izel_lexer::Lexer::new(src_unclosed, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = l.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            toks
        };
        let mut parser2 = izel_parser::Parser::new(tokens2, src_unclosed.to_string());
        let cst2 = parser2.parse_source_file();
        let file2 = Lowerer::new(src_unclosed).lower_module(&cst2);
        assert!(format!("{:?}", file2).contains(r#"("x", Ident("x""#));
    }
}
