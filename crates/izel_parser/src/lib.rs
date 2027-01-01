#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![allow(clippy::match_like_matches_macro, clippy::useless_conversion)]
pub mod ast;
pub mod contracts;
pub mod cst;
pub mod eval;
pub mod expr;

use crate::cst::{NodeKind, SyntaxElement, SyntaxNode};
use crate::expr::Precedence;
use izel_lexer::{Token, TokenKind};

pub const MAX_PARSER_RECURSION_DEPTH: usize = 96;

pub struct Parser {
    pub tokens: Vec<Token>,
    pub pos: usize,
    pub source: String,
    pub condition_expr_depth: usize,
    pub generic_arg_depth: usize,
    pub recursion_depth: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>, source: String) -> Self {
        Self {
            tokens,
            pos: 0,
            source,
            condition_expr_depth: 0,
            generic_arg_depth: 0,
            recursion_depth: 0,
        }
    }

    /// Parses the entire token stream into a SourceFile CST node.
    pub fn parse_source_file(&mut self) -> SyntaxNode {
        let mut children = vec![];
        while self.current_kind() != TokenKind::Eof {
            let start_pos = self.pos;
            let decl = self.parse_decl();
            children.push(SyntaxElement::Node(decl));
            children.extend(self.eat_trivia().into_iter());

            self.ensure_progress_at_or_before(start_pos);
        }
        SyntaxNode::new(NodeKind::SourceFile, children)
    }

    pub fn parse_decl(&mut self) -> SyntaxNode {
        if self.recursion_depth >= MAX_PARSER_RECURSION_DEPTH {
            let mut children = self.eat_trivia();
            if self.current_kind() != TokenKind::Eof {
                children.push(SyntaxElement::Token(self.bump()));
            }
            return SyntaxNode::new(NodeKind::Error, children);
        }
        self.recursion_depth += 1;
        let res = self.parse_decl_inner();
        self.recursion_depth -= 1;
        res
    }

    fn parse_decl_inner(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();

        // Handle attributes (@attr or @attr(args) or #[attr])
        if self.current_kind() == TokenKind::At || self.current_kind() == TokenKind::Pound {
            children.push(SyntaxElement::Node(self.parse_attributes()));
            children.extend(self.eat_trivia());
        }

        // Handle modifiers (open/hidden/pure/sole/etc)
        while matches!(
            self.current_kind(),
            TokenKind::Open
                | TokenKind::Hidden
                | TokenKind::Pkg
                | TokenKind::Pure
                | TokenKind::Sole
                | TokenKind::Flow
                | TokenKind::Comptime
                | TokenKind::Extern
        ) {
            let kind = self.current_kind();
            children.push(SyntaxElement::Token(self.bump()));
            if kind == TokenKind::Pkg && self.current_kind() == TokenKind::OpenParen {
                children.push(SyntaxElement::Token(self.bump())); // (
                children.extend(self.eat_trivia());
                while self.current_kind() != TokenKind::CloseParen
                    && self.current_kind() != TokenKind::Eof
                {
                    if matches!(
                        self.current_kind(),
                        TokenKind::Ident | TokenKind::DoubleColon
                    ) {
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                    } else {
                        break;
                    }
                }
                if self.current_kind() == TokenKind::CloseParen {
                    children.push(SyntaxElement::Token(self.bump())); // )
                }
            }
            children.extend(self.eat_trivia().into_iter());
        }

        match self.current_kind() {
            TokenKind::Forge => {
                children.push(SyntaxElement::Token(self.bump())); // forge
                self.parse_forge_after_keyword(children)
            }
            TokenKind::Shape => {
                children.push(SyntaxElement::Token(self.bump())); // shape
                self.parse_shape_after_keyword(children)
            }
            TokenKind::Scroll => {
                children.push(SyntaxElement::Token(self.bump())); // scroll
                self.parse_scroll_after_keyword(children)
            }
            TokenKind::Ward => {
                children.push(SyntaxElement::Token(self.bump())); // ward
                self.parse_ward_after_keyword(children)
            }
            TokenKind::Macro => {
                children.push(SyntaxElement::Token(self.bump())); // macro
                self.parse_macro_after_keyword(children)
            }
            TokenKind::Dual => {
                children.push(SyntaxElement::Token(self.bump())); // dual
                self.parse_dual_after_keyword(children)
            }
            TokenKind::Weave => {
                children.push(SyntaxElement::Token(self.bump())); // weave
                self.parse_weave_after_keyword(children)
            }
            TokenKind::Impl => {
                children.push(SyntaxElement::Token(self.bump())); // impl
                self.parse_impl_after_keywords(children)
            }
            TokenKind::Type => {
                children.push(SyntaxElement::Token(self.bump())); // type
                self.parse_type_after_keyword(children)
            }
            TokenKind::Draw => {
                children.push(SyntaxElement::Token(self.bump())); // draw
                self.parse_draw_after_keyword(children)
            }
            TokenKind::Static => {
                children.push(SyntaxElement::Token(self.bump())); // static
                self.parse_static_after_keyword(children)
            }
            TokenKind::Echo => {
                children.push(SyntaxElement::Token(self.bump())); // echo
                self.parse_echo_after_keyword(children)
            }
            TokenKind::Bridge => {
                children.push(SyntaxElement::Token(self.bump())); // bridge
                self.parse_bridge_after_keyword(children)
            }
            _ => self.parse_stmt_after_trivia(children),
        }
    }

    fn parse_type_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // name
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Equal {
            children.push(SyntaxElement::Token(self.bump())); // =
            children.extend(self.eat_trivia());
            children.push(SyntaxElement::Node(self.parse_type()));
        }
        SyntaxNode::new(NodeKind::TypeAlias, children)
    }

    fn parse_macro_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // macro name
        }

        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Bang {
            children.push(SyntaxElement::Token(self.bump())); // !
        }

        children.extend(self.eat_trivia());
        if matches!(
            self.current_kind(),
            TokenKind::OpenParen | TokenKind::OpenBracket
        ) {
            let open = self.current_kind();
            let close = if open == TokenKind::OpenParen {
                TokenKind::CloseParen
            } else {
                TokenKind::CloseBracket
            };

            children.push(SyntaxElement::Token(self.bump())); // ( or [
            children.extend(self.eat_trivia());

            while self.current_kind() != close && self.current_kind() != TokenKind::Eof {
                let start = self.pos;
                if self.current_kind() == TokenKind::DotDot {
                    children.push(SyntaxElement::Token(self.bump())); // ..
                    children.extend(self.eat_trivia());
                }

                if self.is_naming_ident() {
                    children.push(SyntaxElement::Token(self.bump())); // param name
                } else {
                    children.push(SyntaxElement::Token(self.bump()));
                }

                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::Comma {
                    children.push(SyntaxElement::Token(self.bump()));
                    children.extend(self.eat_trivia());
                }

                self.ensure_progress(start);
            }

            if self.current_kind() == close {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }

        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }

        SyntaxNode::new(NodeKind::MacroDecl, children)
    }

    fn parse_echo_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }
        SyntaxNode::new(NodeKind::EchoDecl, children)
    }

    fn parse_bridge_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if let TokenKind::Str { terminated } = self.current_kind() {
            let tok = self.bump();
            if terminated {
                children.push(SyntaxElement::Token(tok)); // abi string
            } else {
                children.push(SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Error,
                    vec![SyntaxElement::Token(tok)],
                )));
            }
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Token(self.bump())); // {
            children.extend(self.eat_trivia());
            while self.current_kind() != TokenKind::CloseBrace
                && self.current_kind() != TokenKind::Eof
            {
                let start = self.pos;
                children.push(SyntaxElement::Node(self.parse_decl()));
                children.extend(self.eat_trivia());
                self.ensure_progress(start);
            }
            if self.current_kind() == TokenKind::CloseBrace {
                children.push(SyntaxElement::Token(self.bump())); // }
            }
        }
        SyntaxNode::new(NodeKind::BridgeDecl, children)
    }

    fn parse_forge_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // name
        }

        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Lt {
            children.push(SyntaxElement::Node(self.parse_generic_params()));
        }

        // Params
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenParen {
            children.push(SyntaxElement::Token(self.bump())); // (
            children.extend(self.eat_trivia());
            while self.current_kind() != TokenKind::CloseParen
                && self.current_kind() != TokenKind::Eof
            {
                let start = self.pos;
                children.push(SyntaxElement::Node(self.parse_param()));
                children.extend(self.eat_trivia().into_iter());
                if self.current_kind() == TokenKind::Comma {
                    children.push(SyntaxElement::Token(self.bump()));
                    children.extend(self.eat_trivia().into_iter());
                }
                self.ensure_progress(start); // Safety bump
            }
            if self.current_kind() == TokenKind::CloseParen {
                children.push(SyntaxElement::Token(self.bump())); // )
            }
        }

        // Return type
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Arrow {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            children.push(SyntaxElement::Node(self.parse_type()));
        }

        // Effects
        children.extend(self.eat_trivia());
        children.extend(self.parse_effects());

        // Block
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }

        SyntaxNode::new(NodeKind::ForgeDecl, children)
    }

    fn parse_shape_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Impl {
            children.push(SyntaxElement::Token(self.bump())); // impl
            return self.parse_impl_after_keywords(children);
        }

        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // name
        }

        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Lt {
            children.push(SyntaxElement::Node(self.parse_generic_params()));
        }

        children.extend(self.eat_trivia());
        if self.current_kind() != TokenKind::OpenBrace {
            return SyntaxNode::new(NodeKind::ShapeDecl, children);
        }
        children.push(SyntaxElement::Token(self.bump()));
        children.extend(self.eat_trivia());
        while self.current_kind() != TokenKind::CloseBrace && self.current_kind() != TokenKind::Eof
        {
            let start = self.pos;
            children.push(SyntaxElement::Node(self.parse_field()));
            children.extend(self.eat_trivia().into_iter());
            self.ensure_progress(start); // Safety bump
        }
        if self.current_kind() == TokenKind::CloseBrace {
            children.push(SyntaxElement::Token(self.bump()));
        }

        SyntaxNode::new(NodeKind::ShapeDecl, children)
    }

    fn parse_impl_after_keywords(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Node(self.parse_type()));
        children.extend(self.eat_trivia());

        if self.current_kind() == TokenKind::For {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            children.push(SyntaxElement::Node(self.parse_type()));
            children.extend(self.eat_trivia());
        }
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            while self.current_kind() != TokenKind::CloseBrace
                && self.current_kind() != TokenKind::Eof
            {
                let start = self.pos;
                children.push(SyntaxElement::Node(self.parse_decl()));
                children.extend(self.eat_trivia().into_iter());
                self.ensure_progress(start); // Safety bump
            }
            if self.current_kind() == TokenKind::CloseBrace {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }

        SyntaxNode::new(NodeKind::ImplBlock, children)
    }

    pub fn parse_pattern(&mut self) -> SyntaxNode {
        if self.recursion_depth >= MAX_PARSER_RECURSION_DEPTH {
            let mut children = self.eat_trivia();
            if self.current_kind() != TokenKind::Eof {
                children.push(SyntaxElement::Token(self.bump()));
            }
            return SyntaxNode::new(NodeKind::Error, children);
        }
        self.recursion_depth += 1;
        let res = self.parse_pattern_inner();
        self.recursion_depth -= 1;
        res
    }

    fn parse_pattern_inner(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();
        match self.current_kind() {
            TokenKind::Tilde => {
                children.push(SyntaxElement::Token(self.bump())); // ~
                children.extend(self.eat_trivia());
                if self.is_naming_ident() {
                    children.push(SyntaxElement::Token(self.bump())); // name
                }
            }
            TokenKind::OpenParen => {
                children.push(SyntaxElement::Token(self.bump())); // (
                children.extend(self.eat_trivia());
                while self.current_kind() != TokenKind::CloseParen
                    && self.current_kind() != TokenKind::Eof
                {
                    let start = self.pos;
                    children.push(SyntaxElement::Node(self.parse_pattern()));
                    children.extend(self.eat_trivia());
                    if self.current_kind() == TokenKind::Comma {
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                    }
                    self.ensure_progress(start);
                }
                if self.current_kind() == TokenKind::CloseParen {
                    children.push(SyntaxElement::Token(self.bump()));
                }
            }
            TokenKind::OpenBracket => {
                children.push(SyntaxElement::Token(self.bump())); // [
                children.extend(self.eat_trivia());
                while self.current_kind() != TokenKind::CloseBracket
                    && self.current_kind() != TokenKind::Eof
                {
                    let start = self.pos;
                    // Check for rest spread
                    if self.current_kind() == TokenKind::DotDot {
                        children.push(SyntaxElement::Token(self.bump())); // ...
                        children.extend(self.eat_trivia());
                        if self.is_naming_ident() {
                            children.push(SyntaxElement::Token(self.bump())); // rest name
                        }
                    } else {
                        children.push(SyntaxElement::Node(self.parse_pattern()));
                    }
                    children.extend(self.eat_trivia());
                    if self.current_kind() == TokenKind::Comma {
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                    }
                    self.ensure_progress(start);
                }
                if self.current_kind() == TokenKind::CloseBracket {
                    children.push(SyntaxElement::Token(self.bump()));
                }
            }
            TokenKind::Str { terminated: false }
            | TokenKind::InterpolatedStr { terminated: false }
            | TokenKind::Char { terminated: false }
            | TokenKind::Byte { terminated: false }
            | TokenKind::ByteStr { terminated: false } => {
                let tok = self.bump();
                children.push(SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::Error,
                    vec![SyntaxElement::Token(tok)],
                )));
            }
            TokenKind::Int { .. }
            | TokenKind::Str { terminated: true }
            | TokenKind::InterpolatedStr { terminated: true }
            | TokenKind::Char { terminated: true }
            | TokenKind::Byte { terminated: true }
            | TokenKind::ByteStr { terminated: true }
            | TokenKind::True
            | TokenKind::False
            | TokenKind::Nil => {
                children.push(SyntaxElement::Token(self.bump())); // Literal pattern
            }
            _ => {
                // Must be struct or variant or simple ident
                if self.is_naming_ident() {
                    children.push(SyntaxElement::Token(self.bump()));
                    children.extend(self.eat_trivia());
                    // Qualified path prefix (`Mod::Item`)
                    while self.current_kind() == TokenKind::DoubleColon {
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                        if self.is_naming_ident() {
                            children.push(SyntaxElement::Token(self.bump()));
                        }
                        children.extend(self.eat_trivia());
                    }
                    if self.current_kind() == TokenKind::OpenBrace {
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                        while self.current_kind() != TokenKind::CloseBrace
                            && self.current_kind() != TokenKind::Eof
                        {
                            let start = self.pos;
                            if self.is_naming_ident() {
                                children.push(SyntaxElement::Token(self.bump()));
                                children.extend(self.eat_trivia());
                                if self.current_kind() == TokenKind::Colon {
                                    children.push(SyntaxElement::Token(self.bump()));
                                    children.extend(self.eat_trivia());
                                    children.push(SyntaxElement::Node(self.parse_pattern()));
                                    children.extend(self.eat_trivia());
                                }
                            } else {
                                children.push(SyntaxElement::Node(self.parse_pattern()));
                                children.extend(self.eat_trivia());
                            }
                            if self.current_kind() == TokenKind::Comma {
                                children.push(SyntaxElement::Token(self.bump()));
                                children.extend(self.eat_trivia());
                            }
                            self.ensure_progress(start);
                        }
                        if self.current_kind() == TokenKind::CloseBrace {
                            children.push(SyntaxElement::Token(self.bump()));
                        }
                    } else if self.current_kind() == TokenKind::OpenParen {
                        // Variant with data `Some(x)`
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                        while self.current_kind() != TokenKind::CloseParen
                            && self.current_kind() != TokenKind::Eof
                        {
                            let start = self.pos;
                            children.push(SyntaxElement::Node(self.parse_pattern()));
                            children.extend(self.eat_trivia());
                            if self.current_kind() == TokenKind::Comma {
                                children.push(SyntaxElement::Token(self.bump()));
                                children.extend(self.eat_trivia());
                            }
                            self.ensure_progress(start);
                        }
                        if self.current_kind() == TokenKind::CloseParen {
                            children.push(SyntaxElement::Token(self.bump()));
                        }
                    }
                }
            }
        }

        children.extend(self.eat_trivia());
        // Handle Or patterns e.g. Pat | Pat
        if self.current_kind() == TokenKind::Bar {
            let lhs = SyntaxNode::new(NodeKind::Pattern, children);
            let mut or_children = vec![SyntaxElement::Node(lhs)];
            or_children.push(SyntaxElement::Token(self.bump()));
            or_children.push(SyntaxElement::Node(self.parse_pattern()));
            return SyntaxNode::new(NodeKind::Pattern, or_children);
        }

        SyntaxNode::new(NodeKind::Pattern, children)
    }

    fn parse_scroll_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // name
        }

        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            while self.current_kind() != TokenKind::CloseBrace
                && self.current_kind() != TokenKind::Eof
            {
                let start = self.pos;
                children.push(SyntaxElement::Node(self.parse_variant()));
                children.extend(self.eat_trivia().into_iter());
                self.ensure_progress(start); // Safety bump
            }
            if self.current_kind() == TokenKind::CloseBrace {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }

        SyntaxNode::new(NodeKind::ScrollDecl, children)
    }

    fn parse_variant(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();

        // Visibility
        while matches!(
            self.current_kind(),
            TokenKind::Open | TokenKind::Hidden | TokenKind::Pkg
        ) {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
        }

        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump()));

            children.extend(self.eat_trivia());
            // Optional data Circle { radius: f64 } or Point(f64, f64)
            if self.current_kind() == TokenKind::OpenBrace {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia());
                while self.current_kind() != TokenKind::CloseBrace
                    && self.current_kind() != TokenKind::Eof
                {
                    children.push(SyntaxElement::Node(self.parse_field()));
                    children.extend(self.eat_trivia());
                }
                if self.current_kind() == TokenKind::CloseBrace {
                    children.push(SyntaxElement::Token(self.bump()));
                }
            } else if self.current_kind() == TokenKind::OpenParen {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia());
                while self.current_kind() != TokenKind::CloseParen
                    && self.current_kind() != TokenKind::Eof
                {
                    children.push(SyntaxElement::Node(self.parse_type()));
                    children.extend(self.eat_trivia());
                    if self.current_kind() == TokenKind::Comma {
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                    }
                }
                if self.current_kind() == TokenKind::CloseParen {
                    children.push(SyntaxElement::Token(self.bump()));
                }
            }
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Comma {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::Variant, children)
    }

    pub fn parse_type(&mut self) -> SyntaxNode {
        if self.recursion_depth >= MAX_PARSER_RECURSION_DEPTH {
            let mut children = self.eat_trivia();
            if self.current_kind() != TokenKind::Eof {
                children.push(SyntaxElement::Token(self.bump()));
            }
            return SyntaxNode::new(NodeKind::Error, children);
        }
        self.recursion_depth += 1;
        let res = self.parse_type_inner();
        self.recursion_depth -= 1;
        res
    }

    pub(crate) fn peek_non_trivia_kind(&self) -> TokenKind {
        let mut idx = self.pos;
        while let Some(tok) = self.tokens.get(idx) {
            if !matches!(tok.kind, TokenKind::Whitespace | TokenKind::Comment) {
                return tok.kind;
            }
            idx += 1;
        }
        TokenKind::Eof
    }

    fn parse_type_inner(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();
        match self.current_kind() {
            TokenKind::Question => {
                children.push(SyntaxElement::Token(self.bump()));
                children.push(SyntaxElement::Node(self.parse_type()));
                SyntaxNode::new(NodeKind::OptionalType, children)
            }
            TokenKind::Star | TokenKind::Ampersand | TokenKind::AmpersandTilde => {
                children.push(SyntaxElement::Token(self.bump()));
                if self.current_kind() == TokenKind::Tilde {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                children.push(SyntaxElement::Node(self.parse_type()));
                SyntaxNode::new(NodeKind::PointerType, children)
            }
            TokenKind::OpenBracket => {
                children.push(SyntaxElement::Token(self.bump())); // [
                children.extend(self.eat_trivia());
                children.push(SyntaxElement::Node(self.parse_type()));
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::Semicolon {
                    children.push(SyntaxElement::Token(self.bump()));
                    let saved_depth = self.generic_arg_depth;
                    self.generic_arg_depth = 0;
                    children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                    self.generic_arg_depth = saved_depth;
                    children.extend(self.eat_trivia());
                }
                if self.current_kind() == TokenKind::CloseBracket {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                SyntaxNode::new(NodeKind::SliceType, children)
            }
            TokenKind::Raw => {
                let mut node = self.parse_raw_expr();
                if !children.is_empty() {
                    children.append(&mut node.children);
                    node.children = children;
                }
                node
            }
            _ => {
                let mut res = if self.is_naming_ident() {
                    let mut node =
                        SyntaxNode::new(NodeKind::Ident, vec![SyntaxElement::Token(self.bump())]);
                    while self.peek_non_trivia_kind() == TokenKind::DoubleColon {
                        let trivia = self.eat_trivia();
                        let mut path_children = vec![SyntaxElement::Node(node)];
                        path_children.extend(trivia);
                        path_children.push(SyntaxElement::Token(self.bump())); // ::
                        path_children.extend(self.eat_trivia());
                        if self.is_naming_ident() {
                            path_children.push(SyntaxElement::Token(self.bump()));
                        }
                        node = SyntaxNode::new(NodeKind::PathExpr, path_children);
                    }
                    node
                } else {
                    self.parse_expr(Precedence::Call)
                };

                if !children.is_empty() {
                    children.append(&mut res.children);
                    res.children = children;
                }

                if self.peek_non_trivia_kind() == TokenKind::Lt
                    && matches!(res.kind, NodeKind::Ident | NodeKind::PathExpr)
                {
                    let mut ty_children = vec![SyntaxElement::Node(res)];
                    ty_children.extend(self.eat_trivia());
                    ty_children.push(SyntaxElement::Node(self.parse_generic_args()));
                    res = SyntaxNode::new(NodeKind::Type, ty_children);
                }

                if self.current_kind() == TokenKind::Bang {
                    res = self.parse_postfix_bang(res);
                }

                res
            }
        }
    }

    fn parse_ward_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // name
        }

        children.extend(self.eat_trivia());
        if self.current_kind() != TokenKind::OpenBrace {
            return SyntaxNode::new(NodeKind::WardDecl, children);
        }
        children.push(SyntaxElement::Token(self.bump()));
        children.extend(self.eat_trivia());
        while self.current_kind() != TokenKind::CloseBrace && self.current_kind() != TokenKind::Eof
        {
            let start = self.pos;
            children.push(SyntaxElement::Node(self.parse_decl()));
            children.extend(self.eat_trivia().into_iter());
            self.ensure_progress(start); // Safety bump
        }
        if self.current_kind() == TokenKind::CloseBrace {
            children.push(SyntaxElement::Token(self.bump()));
        }

        SyntaxNode::new(NodeKind::WardDecl, children)
    }

    fn parse_dual_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        let mut is_shape = false;
        if self.current_kind() == TokenKind::Shape {
            children.push(SyntaxElement::Token(self.bump())); // shape
            is_shape = true;
        }

        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // name
        }

        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Lt {
            children.push(SyntaxElement::Node(self.parse_generic_params()));
        }

        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            while self.current_kind() != TokenKind::CloseBrace
                && self.current_kind() != TokenKind::Eof
            {
                let start = self.pos;
                if is_shape {
                    // Peek if it's a declaration (starting with forge, shape, etc)
                    if matches!(
                        self.current_kind(),
                        TokenKind::Forge
                            | TokenKind::Shape
                            | TokenKind::Scroll
                            | TokenKind::Dual
                            | TokenKind::Weave
                            | TokenKind::Ward
                            | TokenKind::Impl
                            | TokenKind::Type
                            | TokenKind::Draw
                    ) {
                        children.push(SyntaxElement::Node(self.parse_decl()));
                    } else {
                        children.push(SyntaxElement::Node(self.parse_field()));
                    }
                } else {
                    children.push(SyntaxElement::Node(self.parse_decl()));
                }
                children.extend(self.eat_trivia().into_iter());
                self.ensure_progress(start); // Safety bump
            }
            if self.current_kind() == TokenKind::CloseBrace {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }

        SyntaxNode::new(NodeKind::DualDecl, children)
    }

    fn parse_weave_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        // Could be a name (definition) or a path (implementation)
        // If it's followed by 'for', it's an implementation.
        // But parse_type handles both.
        children.push(SyntaxElement::Node(self.parse_type()));
        children.extend(self.eat_trivia());

        // Support inheritance: weave Drawable : Parent1 + Parent2
        if self.current_kind() == TokenKind::Colon {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            while self.current_kind() != TokenKind::OpenBrace
                && self.current_kind() != TokenKind::Eof
            {
                children.push(SyntaxElement::Node(self.parse_type()));
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::Plus {
                    children.push(SyntaxElement::Token(self.bump()));
                    children.extend(self.eat_trivia());
                } else {
                    break;
                }
            }
        }

        if self.current_kind() == TokenKind::For {
            children.push(SyntaxElement::Token(self.bump()));
            return self.parse_impl_after_keywords(children); // Treat weave...for as an ImplBlock too
        }

        if self.current_kind() != TokenKind::OpenBrace {
            return SyntaxNode::new(NodeKind::WeaveDecl, children);
        }
        children.push(SyntaxElement::Token(self.bump()));
        children.extend(self.eat_trivia());
        while self.current_kind() != TokenKind::CloseBrace && self.current_kind() != TokenKind::Eof
        {
            let start = self.pos;
            children.push(SyntaxElement::Node(self.parse_decl()));
            children.extend(self.eat_trivia().into_iter());
            self.ensure_progress(start); // Safety bump
        }
        if self.current_kind() == TokenKind::CloseBrace {
            children.push(SyntaxElement::Token(self.bump()));
        }

        SyntaxNode::new(NodeKind::WeaveDecl, children)
    }

    fn parse_draw_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        // Simple path parsing: ident (:: ident)* (:: *)?
        loop {
            if self.is_naming_ident() || self.current_kind() == TokenKind::Star {
                children.push(SyntaxElement::Token(self.bump()));
            } else {
                break;
            }
            children.extend(self.eat_trivia());
            if self.current_kind() == TokenKind::DoubleColon
                || self.current_kind() == TokenKind::Slash
            {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia());
            } else {
                break;
            }
        }
        if self.current_kind() == TokenKind::Semicolon {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::DrawDecl, children)
    }

    #[cfg(test)]
    pub(crate) fn has_closing_angles_from(&self, scan: usize, needed_gt: usize) -> bool {
        let mut memo = std::collections::HashMap::new();
        self.has_closing_angles_from_memo(scan, needed_gt, &mut memo)
    }

    fn has_closing_angles_from_memo(
        &self,
        mut scan: usize,
        needed_gt: usize,
        memo: &mut std::collections::HashMap<(usize, usize), bool>,
    ) -> bool {
        if let Some(&cached) = memo.get(&(scan, needed_gt)) {
            return cached;
        }
        let start = scan;
        let mut delim_stack: Vec<TokenKind> = Vec::new();
        let mut angle_depth = 0usize;
        let mut found_gt = 0usize;
        let mut result = false;
        while let Some(tok) = self.tokens.get(scan) {
            let at_top = delim_stack.is_empty();
            match tok.kind {
                TokenKind::OpenParen | TokenKind::OpenBracket => delim_stack.push(tok.kind),
                TokenKind::CloseParen => {
                    if delim_stack.pop() != Some(TokenKind::OpenParen) {
                        break;
                    }
                }
                TokenKind::CloseBracket => {
                    if delim_stack.pop() != Some(TokenKind::OpenBracket) {
                        break;
                    }
                }
                TokenKind::Lt if at_top => {
                    let is_shl = self
                        .tokens
                        .get(scan + 1)
                        .is_some_and(|n| n.kind == TokenKind::Lt && n.span.lo == tok.span.hi);
                    if is_shl {
                        scan += 2;
                        continue;
                    }
                    angle_depth += 1;
                }
                TokenKind::Gt if at_top => {
                    let remaining_gt = needed_gt.saturating_sub(found_gt);
                    if self.is_shr_at_memo(scan, angle_depth + remaining_gt, memo) {
                        scan += 2;
                        continue;
                    }
                    if angle_depth > 0 {
                        angle_depth -= 1;
                    } else {
                        found_gt += 1;
                        if found_gt >= needed_gt {
                            result = true;
                            break;
                        }
                    }
                }
                #[allow(clippy::collapsible_match)]
                TokenKind::Semicolon | TokenKind::OpenBrace | TokenKind::CloseBrace => {
                    if at_top {
                        break;
                    }
                }
                _ => {}
            }
            scan += 1;
        }
        memo.insert((start, needed_gt), result);
        result
    }

    pub(crate) fn is_shr_at(&self, idx: usize, needed_gt: usize) -> bool {
        let mut memo = std::collections::HashMap::new();
        self.is_shr_at_memo(idx, needed_gt, &mut memo)
    }

    fn is_shr_at_memo(
        &self,
        idx: usize,
        needed_gt: usize,
        memo: &mut std::collections::HashMap<(usize, usize), bool>,
    ) -> bool {
        needed_gt > 0
            && self.tokens.get(idx).is_some_and(|cur| {
                cur.kind == TokenKind::Gt
                    && self
                        .tokens
                        .get(idx + 1)
                        .is_some_and(|n| n.kind == TokenKind::Gt && n.span.lo == cur.span.hi)
                    && self
                        .tokens
                        .get(idx + 2..)
                        .and_then(|slice| {
                            slice.iter().find(|tok| {
                                !matches!(tok.kind, TokenKind::Whitespace | TokenKind::Comment)
                            })
                        })
                        .is_some_and(|after| {
                            matches!(
                                after.kind,
                                TokenKind::Int { .. }
                                    | TokenKind::Float
                                    | TokenKind::Str { .. }
                                    | TokenKind::InterpolatedStr { .. }
                                    | TokenKind::Char { .. }
                                    | TokenKind::Byte { .. }
                                    | TokenKind::ByteStr { .. }
                                    | TokenKind::Ident
                                    | TokenKind::OpenParen
                                    | TokenKind::OpenBracket
                                    | TokenKind::Minus
                                    | TokenKind::Bang
                                    | TokenKind::Tilde
                                    | TokenKind::Not
                                    | TokenKind::Ampersand
                                    | TokenKind::Star
                                    | TokenKind::Given
                                    | TokenKind::True
                                    | TokenKind::False
                                    | TokenKind::Nil
                            )
                        })
                    && self.has_closing_angles_from_memo(idx + 2, needed_gt, memo)
            })
    }

    pub(crate) fn is_shr_in_generic_args(&self, idx: usize) -> bool {
        self.is_shr_at(idx, self.generic_arg_depth)
    }

    fn parse_generic_params(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();
        let open = self.current_kind();
        if open == TokenKind::Lt || open == TokenKind::OpenBracket {
            children.push(SyntaxElement::Token(self.bump()));
            let close = if open == TokenKind::Lt {
                TokenKind::Gt
            } else {
                TokenKind::CloseBracket
            };
            children.extend(self.eat_trivia().into_iter());

            while self.current_kind() != close && self.current_kind() != TokenKind::Eof {
                let start = self.pos;
                let mut param_children = self.eat_trivia();
                if self.is_naming_ident() {
                    param_children.push(SyntaxElement::Token(self.bump()));
                    param_children.extend(self.eat_trivia().into_iter());
                    if self.current_kind() == TokenKind::Colon {
                        param_children.push(SyntaxElement::Token(self.bump()));
                        param_children.extend(self.eat_trivia().into_iter());
                        if self.is_naming_ident() {
                            param_children.push(SyntaxElement::Token(self.bump()));
                        }
                    }
                }
                children.push(SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::GenericParam,
                    param_children,
                )));
                children.extend(self.eat_trivia().into_iter());
                if self.current_kind() == TokenKind::Comma {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                children.extend(self.eat_trivia().into_iter());
                self.ensure_progress(start); // Safety bump
            }
            if self.current_kind() == close {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }
        SyntaxNode::new(NodeKind::GenericParams, children)
    }

    fn parse_generic_args(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();
        let open = self.current_kind();
        if open == TokenKind::Lt || open == TokenKind::OpenBracket {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            let close = if open == TokenKind::Lt {
                TokenKind::Gt
            } else {
                TokenKind::CloseBracket
            };

            if open == TokenKind::Lt {
                self.generic_arg_depth += 1;
            }
            while self.current_kind() != close && self.current_kind() != TokenKind::Eof {
                let start = self.pos;
                let skip_trivia_from = |mut idx: usize| -> usize {
                    while self.tokens.get(idx).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
                    }) {
                        idx += 1;
                    }
                    idx
                };
                // Walk past any `::Ident` path segments (e.g. `M::C + 1`)
                let mut next_idx = skip_trivia_from(self.pos + 1);
                while self
                    .tokens
                    .get(next_idx)
                    .is_some_and(|t| t.kind == TokenKind::DoubleColon)
                {
                    let seg = skip_trivia_from(next_idx + 1);
                    if self
                        .tokens
                        .get(seg)
                        .is_some_and(|t| t.kind == TokenKind::Ident)
                    {
                        next_idx = skip_trivia_from(seg + 1);
                    } else {
                        break;
                    }
                }
                let next_after_cur = self.tokens.get(next_idx).map_or(TokenKind::Eof, |t| t.kind);
                let is_shl_after_cur = self.tokens.get(next_idx).is_some_and(|cur| {
                    cur.kind == TokenKind::Lt
                        && self
                            .tokens
                            .get(next_idx + 1)
                            .is_some_and(|n| n.kind == TokenKind::Lt && n.span.lo == cur.span.hi)
                });
                let is_shr_after_cur = self.is_shr_in_generic_args(next_idx);
                let is_lt_cmp_after_cur = !is_shl_after_cur && next_after_cur == TokenKind::Lt && {
                    let mut angle_depth = 1usize;
                    let mut paren_depth = 0usize;
                    let mut bracket_depth = 0usize;
                    let mut closed_outer = false;
                    let mut scan = next_idx + 1;
                    while let Some(tok) = self.tokens.get(scan) {
                        let at_top = paren_depth == 0 && bracket_depth == 0;
                        match tok.kind {
                            TokenKind::OpenParen => paren_depth += 1,
                            TokenKind::CloseParen => {
                                if paren_depth == 0 {
                                    break;
                                }
                                paren_depth -= 1;
                            }
                            TokenKind::OpenBracket => bracket_depth += 1,
                            TokenKind::CloseBracket => {
                                if bracket_depth == 0 {
                                    break;
                                }
                                bracket_depth -= 1;
                            }
                            TokenKind::Lt if at_top => {
                                let is_shl = self.tokens.get(scan + 1).is_some_and(|n| {
                                    n.kind == TokenKind::Lt && n.span.lo == tok.span.hi
                                });
                                if is_shl {
                                    scan += 2;
                                    continue;
                                }
                                angle_depth += 1;
                            }
                            TokenKind::Gt if at_top => {
                                if angle_depth > 0 && self.is_shr_at(scan, angle_depth + 1) {
                                    scan += 2;
                                    continue;
                                }
                                if angle_depth == 0 {
                                    closed_outer = true;
                                    break;
                                }
                                angle_depth -= 1;
                            }
                            #[allow(clippy::collapsible_match)]
                            TokenKind::Semicolon | TokenKind::OpenBrace | TokenKind::CloseBrace => {
                                if at_top {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        scan += 1;
                    }
                    !closed_outer
                };
                let is_ident_expr = open == TokenKind::Lt
                    && self.is_naming_ident()
                    && (is_shl_after_cur
                        || is_shr_after_cur
                        || is_lt_cmp_after_cur
                        || matches!(
                            next_after_cur,
                            TokenKind::Plus
                                | TokenKind::Minus
                                | TokenKind::Star
                                | TokenKind::Slash
                                | TokenKind::Percent
                                | TokenKind::Ampersand
                                | TokenKind::Bar
                                | TokenKind::Caret
                                | TokenKind::EqEq
                                | TokenKind::NotEq
                                | TokenKind::Le
                                | TokenKind::Ge
                                | TokenKind::And
                                | TokenKind::Or
                        ));
                let arg =
                    if matches!(
                        self.current_kind(),
                        TokenKind::Ampersand
                            | TokenKind::AmpersandTilde
                            | TokenKind::Star
                            | TokenKind::Question
                            | TokenKind::OpenBracket
                    ) || (open == TokenKind::Lt && self.is_naming_ident() && !is_ident_expr)
                    {
                        self.parse_type()
                    } else {
                        self.parse_expr(Precedence::None)
                    };
                children.push(SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::GenericArg,
                    vec![SyntaxElement::Node(arg)],
                )));
                children.extend(self.eat_trivia().into_iter());
                if self.current_kind() == TokenKind::Comma {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                children.extend(self.eat_trivia().into_iter());
                self.ensure_progress(start); // Safety bump
            }
            if open == TokenKind::Lt {
                self.generic_arg_depth -= 1;
            }
            if self.current_kind() == close {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }
        SyntaxNode::new(NodeKind::GenericArgs, children)
    }

    fn parse_field(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();

        // Visibility
        while matches!(
            self.current_kind(),
            TokenKind::Open | TokenKind::Hidden | TokenKind::Pkg
        ) {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
        }

        // Name
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
        }
        // Colon
        if self.current_kind() == TokenKind::Colon {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
        }
        // Type
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Node(self.parse_type()));
        children.extend(self.eat_trivia());

        if self.current_kind() == TokenKind::Comma {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::Field, children)
    }

    fn parse_param(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();

        // Handle mutability/references prefix: ~ or & or &~
        while matches!(
            self.current_kind(),
            TokenKind::Tilde | TokenKind::Ampersand | TokenKind::AmpersandTilde
        ) {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia().into_iter());
        }

        // Variadic .. prefix
        if self.current_kind() == TokenKind::DotDot {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia().into_iter());
        }

        if self.is_naming_ident() || self.current_kind() == TokenKind::SelfKw {
            children.push(SyntaxElement::Token(self.bump())); // name or self
            children.extend(self.eat_trivia());
            if self.current_kind() == TokenKind::Colon {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia());

                // Old variadic position (removed)

                children.push(SyntaxElement::Node(self.parse_type()));
                children.extend(self.eat_trivia());
            }
            if self.current_kind() == TokenKind::Equal {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia());
                children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
            }
        } else {
            // Error recovery: consume one token to avoid infinite loop
            if self.current_kind() != TokenKind::Eof {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }
        SyntaxNode::new(NodeKind::ParamPart, children)
    }

    pub fn parse_stmt(&mut self) -> SyntaxNode {
        let children = self.eat_trivia();
        self.parse_stmt_after_trivia(children)
    }

    fn parse_stmt_after_trivia(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        match self.current_kind() {
            TokenKind::Let | TokenKind::Tilde => {
                children.push(SyntaxElement::Token(self.bump())); // let or ~
                children.extend(self.eat_trivia());
                children.push(SyntaxElement::Node(self.parse_pattern()));
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::Colon {
                    children.push(SyntaxElement::Token(self.bump()));
                    children.extend(self.eat_trivia());
                    children.push(SyntaxElement::Node(self.parse_type()));
                }
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::Equal {
                    children.push(SyntaxElement::Token(self.bump()));
                    children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                }
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::Semicolon {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                SyntaxNode::new(NodeKind::LetStmt, children)
            }
            TokenKind::Give => {
                let give_tok = self.bump();
                let after_give = give_tok.span.hi.0 as usize;
                children.push(SyntaxElement::Token(give_tok)); // give
                let trivia = self.eat_trivia();
                let trivia_end = self
                    .tokens
                    .get(self.pos)
                    .map(|t| t.span.lo.0 as usize)
                    .unwrap_or(self.source.len());
                let had_newline = self
                    .source
                    .get(after_give..trivia_end)
                    .is_some_and(|txt| txt.contains('\n') || txt.contains('\r'));
                children.extend(trivia);
                let is_stmt_or_decl_boundary = matches!(
                    self.current_kind(),
                    TokenKind::CloseBrace
                        | TokenKind::Semicolon
                        | TokenKind::Eof
                        | TokenKind::Let
                        | TokenKind::Give
                        | TokenKind::Forge
                        | TokenKind::Shape
                        | TokenKind::Scroll
                        | TokenKind::Weave
                        | TokenKind::Impl
                        | TokenKind::Ward
                        | TokenKind::Draw
                        | TokenKind::While
                        | TokenKind::Loop
                        | TokenKind::Each
                        | TokenKind::Break
                        | TokenKind::Next
                        | TokenKind::Else
                );
                if !had_newline && !is_stmt_or_decl_boundary {
                    children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                    children.extend(self.eat_trivia());
                }
                if self.current_kind() == TokenKind::Semicolon {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                SyntaxNode::new(NodeKind::GiveStmt, children)
            }
            TokenKind::OpenBrace => {
                let mut block = self.parse_block();
                if !children.is_empty() {
                    children.append(&mut block.children);
                    block.children = children;
                }
                block
            }
            _ => {
                children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                children.extend(self.eat_trivia());
                if matches!(
                    self.current_kind(),
                    TokenKind::Equal
                        | TokenKind::PlusEqual
                        | TokenKind::MinusEqual
                        | TokenKind::StarEqual
                        | TokenKind::SlashEqual
                        | TokenKind::PercentEqual
                ) {
                    children.push(SyntaxElement::Token(self.bump())); // =, +=, -=, *=, /=, %=
                    children.extend(self.eat_trivia());
                    children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                    children.extend(self.eat_trivia());
                    if self.current_kind() == TokenKind::Semicolon {
                        children.push(SyntaxElement::Token(self.bump()));
                    }
                    return SyntaxNode::new(NodeKind::AssignStmt, children);
                }
                if self.current_kind() == TokenKind::Semicolon {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                SyntaxNode::new(NodeKind::ExprStmt, children)
            }
        }
    }

    pub fn parse_block(&mut self) -> SyntaxNode {
        if self.recursion_depth >= MAX_PARSER_RECURSION_DEPTH {
            if self.current_kind() != TokenKind::Eof {
                let tok = self.bump();
                return SyntaxNode::new(NodeKind::Error, vec![SyntaxElement::Token(tok)]);
            }
            return SyntaxNode::new(NodeKind::Error, vec![]);
        }
        self.recursion_depth += 1;
        let node = self.parse_block_inner();
        self.recursion_depth -= 1;
        node
    }

    fn parse_block_inner(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Token(self.bump()));
            let saved_depth = self.generic_arg_depth;
            self.generic_arg_depth = 0;
            children.extend(self.eat_trivia());
            while self.current_kind() != TokenKind::CloseBrace
                && self.current_kind() != TokenKind::Eof
            {
                let start = self.pos;
                children.push(SyntaxElement::Node(self.parse_stmt()));
                children.extend(self.eat_trivia().into_iter());
                self.ensure_progress(start); // Safety bump
            }
            self.generic_arg_depth = saved_depth;
            if self.current_kind() == TokenKind::CloseBrace {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }
        SyntaxNode::new(NodeKind::Block, children)
    }

    pub fn parse_given_expr(&mut self, children: Vec<SyntaxElement>) -> SyntaxNode {
        if self.recursion_depth >= MAX_PARSER_RECURSION_DEPTH {
            return SyntaxNode::new(NodeKind::GivenExpr, children);
        }
        self.recursion_depth += 1;
        let res = self.parse_given_expr_inner(children);
        self.recursion_depth -= 1;
        res
    }

    fn parse_given_expr_inner(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        self.condition_expr_depth += 1;
        children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
        self.condition_expr_depth -= 1;
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Else {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            if self.current_kind() == TokenKind::Given {
                let next_given_children = vec![SyntaxElement::Token(self.bump())];
                children.push(SyntaxElement::Node(
                    self.parse_given_expr(next_given_children),
                ));
            } else if self.current_kind() == TokenKind::OpenBrace {
                children.push(SyntaxElement::Node(self.parse_block()));
            }
        }
        SyntaxNode::new(NodeKind::GivenExpr, children)
    }

    pub fn parse_branch_expr(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        self.condition_expr_depth += 1;
        children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
        self.condition_expr_depth -= 1;
        children.extend(self.eat_trivia());
        if self.current_kind() != TokenKind::OpenBrace {
            return SyntaxNode::new(NodeKind::BranchExpr, children);
        }
        children.push(SyntaxElement::Token(self.bump()));
        children.extend(self.eat_trivia());
        while self.current_kind() != TokenKind::CloseBrace && self.current_kind() != TokenKind::Eof
        {
            let start = self.pos;
            children.push(SyntaxElement::Node(self.parse_pattern()));
            children.extend(self.eat_trivia().into_iter());
            if self.current_kind() == TokenKind::Given {
                // Guard
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia().into_iter());
                children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                children.extend(self.eat_trivia().into_iter());
            }
            if self.current_kind() == TokenKind::FatArrow {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia().into_iter());
                children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
            }
            children.extend(self.eat_trivia().into_iter());
            if self.current_kind() == TokenKind::Comma {
                children.push(SyntaxElement::Token(self.bump()));
            }
            children.extend(self.eat_trivia().into_iter());
            self.ensure_progress(start); // Safety bump
        }
        if self.current_kind() == TokenKind::CloseBrace {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::BranchExpr, children)
    }

    pub fn parse_loop_expr(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }
        SyntaxNode::new(NodeKind::LoopExpr, children)
    }

    pub fn parse_while_expr(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        self.condition_expr_depth += 1;
        children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
        self.condition_expr_depth -= 1;
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }
        SyntaxNode::new(NodeKind::WhileExpr, children)
    }

    pub fn parse_each_expr(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Node(self.parse_expr(Precedence::Call)));
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::In {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            self.condition_expr_depth += 1;
            children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
            self.condition_expr_depth -= 1;
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }
        SyntaxNode::new(NodeKind::EachExpr, children)
    }

    fn parse_static_after_keyword(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Tilde {
            children.push(SyntaxElement::Token(self.bump())); // ~
        }
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // name
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Colon {
            children.push(SyntaxElement::Token(self.bump())); // :
            children.extend(self.eat_trivia());
            children.push(SyntaxElement::Node(self.parse_type()));
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Equal {
            children.push(SyntaxElement::Token(self.bump())); // =
            children.extend(self.eat_trivia());
            children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
        }
        SyntaxNode::new(NodeKind::StaticDecl, children)
    }

    pub fn parse_bind_expr(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Bar {
            children.push(SyntaxElement::Token(self.bump())); // |
            while self.current_kind() != TokenKind::Bar && self.current_kind() != TokenKind::Eof {
                children.push(SyntaxElement::Token(self.bump())); // Simple param consumption
            }
            if self.current_kind() == TokenKind::Bar {
                children.push(SyntaxElement::Token(self.bump())); // |
            }
        } else if self.current_kind() == TokenKind::Or {
            children.push(SyntaxElement::Token(self.bump())); // || (empty param list)
        }
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
        SyntaxNode::new(NodeKind::BindExpr, children)
    }

    fn eat_trivia(&mut self) -> Vec<SyntaxElement> {
        let mut trivia = Vec::new();
        while self.current_kind() == TokenKind::Whitespace
            || self.current_kind() == TokenKind::Comment
        {
            trivia.push(SyntaxElement::Token(self.bump()));
        }
        trivia
    }

    fn current_kind(&self) -> TokenKind {
        self.tokens
            .get(self.pos)
            .map(|t| t.kind)
            .unwrap_or(TokenKind::Eof)
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens.get(self.pos).cloned().unwrap_or_else(|| {
            Token::new(
                TokenKind::Eof,
                izel_span::Span::new(
                    izel_span::BytePos(0),
                    izel_span::BytePos(0),
                    izel_span::SourceId(0),
                ),
            )
        });
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    fn is_naming_ident(&self) -> bool {
        self.current_kind().is_naming_ident()
    }

    fn parse_effects(&mut self) -> Vec<SyntaxElement> {
        let mut results = vec![];
        while self.current_kind() == TokenKind::Bang {
            let start = self.pos;
            let mut inner = vec![SyntaxElement::Token(self.bump())];
            inner.extend(self.eat_trivia());
            if self.is_naming_ident() {
                inner.push(SyntaxElement::Token(self.bump()));
            }
            results.push(SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Effect,
                inner,
            )));
            results.extend(self.eat_trivia().into_iter());
            self.ensure_progress(start); // Safety bump
        }
        results
    }

    fn parse_raw_expr(&mut self) -> SyntaxNode {
        let mut children = vec![];
        children.push(SyntaxElement::Token(self.bump())); // raw
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        } else {
            children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
        }
        SyntaxNode::new(NodeKind::RawExpr, children)
    }

    fn parse_attributes(&mut self) -> SyntaxNode {
        let mut children = vec![];
        while self.current_kind() == TokenKind::At || self.current_kind() == TokenKind::Pound {
            let start = self.pos;
            children.push(SyntaxElement::Node(self.parse_attribute()));
            children.extend(self.eat_trivia().into_iter());
            self.ensure_progress(start); // Safety bump
        }
        SyntaxNode::new(NodeKind::Attributes, children)
    }

    fn ensure_progress(&mut self, start: usize) {
        if self.pos == start {
            self.bump();
        }
    }

    fn ensure_progress_at_or_before(&mut self, start: usize) {
        if self.pos <= start {
            self.bump();
        }
    }

    fn parse_attribute(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();
        match self.current_kind() {
            TokenKind::At => {
                children.push(SyntaxElement::Token(self.bump())); // @
                children.extend(self.eat_trivia());
                if self.is_naming_ident() {
                    children.push(SyntaxElement::Token(self.bump())); // name
                }
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::OpenParen {
                    children.push(SyntaxElement::Token(self.bump())); // (
                    children.extend(self.eat_trivia().into_iter());
                    while self.current_kind() != TokenKind::CloseParen
                        && self.current_kind() != TokenKind::Eof
                    {
                        let start = self.pos;
                        children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                        children.extend(self.eat_trivia().into_iter());
                        if self.current_kind() == TokenKind::Comma {
                            children.push(SyntaxElement::Token(self.bump()));
                            children.extend(self.eat_trivia().into_iter());
                        }
                        self.ensure_progress(start);
                    }
                    if self.current_kind() == TokenKind::CloseParen {
                        children.push(SyntaxElement::Token(self.bump())); // )
                    }
                }
            }
            TokenKind::Pound => {
                children.push(SyntaxElement::Token(self.bump())); // #
                children.extend(self.eat_trivia());
                if self.current_kind() != TokenKind::OpenBracket {
                    return SyntaxNode::new(NodeKind::Attribute, children);
                }
                children.push(SyntaxElement::Token(self.bump())); // [
                children.extend(self.eat_trivia());
                if self.is_naming_ident() {
                    children.push(SyntaxElement::Token(self.bump())); // name
                }
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::OpenParen {
                    children.push(SyntaxElement::Token(self.bump())); // (
                    children.extend(self.eat_trivia().into_iter());
                    while self.current_kind() != TokenKind::CloseParen
                        && self.current_kind() != TokenKind::Eof
                    {
                        let start = self.pos;
                        children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                        children.extend(self.eat_trivia().into_iter());
                        if self.current_kind() == TokenKind::Comma {
                            children.push(SyntaxElement::Token(self.bump()));
                            children.extend(self.eat_trivia().into_iter());
                        }
                        self.ensure_progress(start);
                    }
                    if self.current_kind() == TokenKind::CloseParen {
                        children.push(SyntaxElement::Token(self.bump())); // )
                    }
                    children.extend(self.eat_trivia());
                }
                if self.current_kind() == TokenKind::CloseBracket {
                    children.push(SyntaxElement::Token(self.bump()));
                }
            }
            _ => {}
        }
        SyntaxNode::new(NodeKind::Attribute, children)
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_lexer::Lexer;

    pub(super) fn parser_from(src: &str) -> Parser {
        let mut lexer = Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let kind = t.kind;
            tokens.push(t);
            if kind == TokenKind::Eof {
                break;
            }
        }
        Parser::new(tokens, src.to_string())
    }

    fn parse_test(src: &str) -> SyntaxNode {
        let mut parser = parser_from(src);
        parser.parse_decl()
    }

    fn parse_source_test(src: &str) -> SyntaxNode {
        let mut parser = parser_from(src);
        parser.parse_source_file()
    }

    fn parse_pattern_test(src: &str) -> SyntaxNode {
        let mut parser = parser_from(src);
        parser.parse_pattern()
    }

    fn parse_type_test(src: &str) -> SyntaxNode {
        let mut parser = parser_from(src);
        parser.parse_type()
    }

    fn contains_kind(node: &SyntaxNode, needle: NodeKind) -> bool {
        if node.kind == needle {
            return true;
        }

        node.children.iter().any(|child| match child {
            SyntaxElement::Node(n) => contains_kind(n, needle),
            SyntaxElement::Token(_) => false,
        })
    }

    fn count_kind(node: &SyntaxNode, needle: NodeKind) -> usize {
        let mut total = usize::from(node.kind == needle);
        for child in &node.children {
            if let SyntaxElement::Node(n) = child {
                total += count_kind(n, needle);
            }
        }
        total
    }

    #[test]
    fn test_parse_dual_decl() {
        let node = parse_test("dual shape JsonFormat<T> { forge encode(&self, val: &T) }");
        assert_eq!(node.kind, NodeKind::DualDecl);
        assert!(node.children.len() > 6); // dual, shape, name, generics, {, forge...
    }

    #[test]
    fn test_parse_bracket_attribute() {
        let node = parse_test("#[intrinsic(\"i32_abs\")] forge abs(x: i32) -> i32");
        assert_eq!(node.kind, NodeKind::ForgeDecl);

        let has_attr = node.children.iter().any(|child| {
            matches!(child, SyntaxElement::Node(n) if n.kind == NodeKind::Attributes
                && n.children.iter().any(|attr_child| matches!(attr_child, SyntaxElement::Node(an) if an.kind == NodeKind::Attribute)))
        });
        assert!(has_attr, "Should have Attribute node");
    }

    #[test]
    fn test_parse_macro_decl() {
        let node = parse_test("macro add_one(x) { x + 1 }");
        assert_eq!(node.kind, NodeKind::MacroDecl);
        assert!(
            node.children
                .iter()
                .any(|c| matches!(c, SyntaxElement::Node(n) if n.kind == NodeKind::Block)),
            "macro declaration should contain a body block"
        );
    }

    #[test]
    fn test_parse_decl_with_pkg_modifier_generic_effects_and_block() {
        let node =
            parse_test("pkg(core::io) forge run<T: Trait>(~self, ..args: i32 = 1) { give 0 }");
        assert_eq!(node.kind, NodeKind::ForgeDecl);
        assert!(contains_kind(&node, NodeKind::GenericParams));
        assert!(contains_kind(&node, NodeKind::ParamPart));
        assert!(contains_kind(&node, NodeKind::Block));
    }

    #[test]
    fn test_parse_pattern_forms_cover_core_branches() {
        for src in [
            "~name",
            "(left, right)",
            "[head, ..tail]",
            "Point::Wrap { x, y }",
            "Some(value)",
            "1 | 2",
            "nil",
        ] {
            let node = parse_pattern_test(src);
            assert_eq!(node.kind, NodeKind::Pattern);
        }
    }

    #[test]
    fn test_parse_type_forms_cover_pointer_optional_raw_and_generic_args() {
        assert_eq!(parse_type_test("*~i32").kind, NodeKind::PointerType);
        assert_eq!(parse_type_test("?i32").kind, NodeKind::OptionalType);
        assert_eq!(parse_type_test("raw { give 1 }").kind, NodeKind::RawExpr);

        let generic = parse_type_test("Result<i32, str>");
        assert!(contains_kind(&generic, NodeKind::GenericArgs));
    }

    #[test]
    fn test_parse_source_covers_shape_impl_weave_dual_ward_draw_and_bind() {
        let root = parse_source_test(
            r#"
shape impl Widget { forge draw(self) { give } }
dual Codec { forge encode(self) { give } }
weave Renderable: Debug + Display { forge render(self) { give } }
weave Renderable for Widget { forge render(self) { give } }
ward Core { forge helper() { let f = bind |x, y| x + y; give 0 } }
draw std/io::*;
"#,
        );

        assert_eq!(root.kind, NodeKind::SourceFile);
        assert!(contains_kind(&root, NodeKind::ImplBlock));
        assert!(contains_kind(&root, NodeKind::DualDecl));
        assert!(contains_kind(&root, NodeKind::WeaveDecl));
        assert!(contains_kind(&root, NodeKind::WardDecl));
        assert!(contains_kind(&root, NodeKind::DrawDecl));
        assert!(contains_kind(&root, NodeKind::BindExpr));
    }

    #[test]
    fn test_parse_decl_accepts_stacked_at_and_bracket_attributes() {
        let node = parse_test("@intrinsic(\"x\", 1) #[bench] forge f() { give }");
        assert_eq!(node.kind, NodeKind::ForgeDecl);
        assert!(contains_kind(&node, NodeKind::Attributes));
        assert!(count_kind(&node, NodeKind::Attribute) >= 2);
    }

    #[test]
    fn test_bump_returns_synthetic_eof_when_token_stream_is_empty() {
        let mut parser = Parser::new(vec![], String::new());
        let token = parser.bump();

        assert_eq!(token.kind, TokenKind::Eof);
        assert_eq!(parser.pos, 0);
    }

    #[test]
    fn test_parse_source_file_recovers_from_unexpected_token() {
        let root = parse_source_test("}");
        assert_eq!(root.kind, NodeKind::SourceFile);
    }

    #[test]
    fn test_parse_pkg_modifier_and_macro_bracket_forms_recovery() {
        let malformed_pkg = parse_test("pkg(,) forge main() { give 0 }");
        assert_eq!(malformed_pkg.kind, NodeKind::ExprStmt);

        let bracket_macro = parse_test("macro demo![x, y]");
        assert_eq!(bracket_macro.kind, NodeKind::MacroDecl);
    }

    #[test]
    fn test_parse_scroll_variants_cover_visibility_and_unterminated_payload_paths() {
        let with_struct_payload = parse_test("scroll Event { open hidden pkg Data { code: i32 ");
        assert_eq!(with_struct_payload.kind, NodeKind::ScrollDecl);

        let with_tuple_payload = parse_test("scroll Event { Data(i32 ");
        assert_eq!(with_tuple_payload.kind, NodeKind::ScrollDecl);
    }

    #[test]
    fn test_parse_control_flow_helpers_cover_branch_given_loop_while_each_and_block_stmt_paths() {
        let mut given = parser_from("cond { give 1 } else given other { give 2 }");
        assert_eq!(given.parse_given_expr(vec![]).kind, NodeKind::GivenExpr);

        let mut branch = parser_from("value { ) _ given cond => 1, _ => 0 }");
        assert_eq!(branch.parse_branch_expr(vec![]).kind, NodeKind::BranchExpr);

        let mut while_expr = parser_from("cond { give 1 }");
        assert_eq!(
            while_expr.parse_while_expr(vec![]).kind,
            NodeKind::WhileExpr
        );

        let mut each_expr = parser_from("item in items { give item }");
        assert_eq!(each_expr.parse_each_expr(vec![]).kind, NodeKind::EachExpr);

        let mut loop_expr = parser_from("{ give 0 }");
        assert_eq!(loop_expr.parse_loop_expr(vec![]).kind, NodeKind::LoopExpr);

        let mut give_stmt = parser_from("give 1;");
        assert_eq!(give_stmt.parse_stmt().kind, NodeKind::GiveStmt);

        let mut block_stmt = parser_from("{ give 1 }");
        assert_eq!(block_stmt.parse_stmt().kind, NodeKind::Block);

        let mut malformed_block = parser_from("{ ) }");
        assert_eq!(malformed_block.parse_block().kind, NodeKind::Block);
    }

    #[test]
    fn test_parse_attribute_default_branch_direct_call() {
        let mut parser = parser_from("forge");
        let attr = parser.parse_attribute();
        assert_eq!(attr.kind, NodeKind::Attribute);
    }

    #[test]
    fn test_parse_macro_and_bridge_variants_cover_uncommon_paths() {
        let macro_bracket = parse_test("macro demo![..args, value]");
        assert_eq!(macro_bracket.kind, NodeKind::MacroDecl);

        let bridge_without_body = parse_test("bridge \"c\"");
        assert_eq!(bridge_without_body.kind, NodeKind::BridgeDecl);
    }

    #[test]
    fn test_parse_pattern_pipe_token_scroll_recovery_and_type_postfix_bang() {
        let tuple_variant = parse_pattern_test("Some(x, y)");
        assert_eq!(tuple_variant.kind, NodeKind::Pattern);

        let or_pattern = parse_pattern_test("left | right");
        assert_eq!(or_pattern.kind, NodeKind::Pattern);
        assert!(or_pattern
            .children
            .iter()
            .any(|c| matches!(c, SyntaxElement::Token(t) if t.kind == TokenKind::Bar)));

        // `|>` is the pipeline operator, not an Or-pattern separator.
        let pipe_pattern = parse_pattern_test("left |> right");
        assert_eq!(pipe_pattern.kind, NodeKind::Pattern);
        assert!(!pipe_pattern
            .children
            .iter()
            .any(|c| matches!(c, SyntaxElement::Token(t) if t.kind == TokenKind::Pipe)));

        let recovered_scroll = parse_test("scroll Events { ) }");
        assert_eq!(recovered_scroll.kind, NodeKind::ScrollDecl);

        let postfix_bang_type = parse_type_test("value! or fallback");
        assert_eq!(postfix_bang_type.kind, NodeKind::CascadeExpr);
    }

    #[test]
    fn test_parse_generic_helpers_and_attribute_commas_cover_bracket_paths() {
        let mut generic_params = parser_from("[T, U]");
        assert_eq!(
            generic_params.parse_generic_params().kind,
            NodeKind::GenericParams
        );

        let mut generic_args = parser_from("[A, B]");
        assert_eq!(
            generic_args.parse_generic_args().kind,
            NodeKind::GenericArgs
        );

        let mut no_generic_params = parser_from("TypeName");
        assert_eq!(
            no_generic_params.parse_generic_params().kind,
            NodeKind::GenericParams
        );

        let mut no_generic_args = parser_from("TypeName");
        assert_eq!(
            no_generic_args.parse_generic_args().kind,
            NodeKind::GenericArgs
        );

        let mut attrs = parser_from("#[attr(a, b)]");
        let parsed_attrs = attrs.parse_attributes();
        assert_eq!(parsed_attrs.kind, NodeKind::Attributes);
        assert!(count_kind(&parsed_attrs, NodeKind::Attribute) >= 1);
    }

    #[test]
    fn test_parse_control_flow_conditions_preserve_following_blocks() {
        let mut given = parser_from("cond { give 1 } else { give 2 }");
        let given_node = given.parse_given_expr(vec![]);
        assert!(count_kind(&given_node, NodeKind::Block) >= 2);

        let mut branch = parser_from("value { _ given cond => 1, _ => 0 }");
        let branch_node = branch.parse_branch_expr(vec![]);
        assert!(count_kind(&branch_node, NodeKind::Pattern) >= 2);

        let mut while_expr = parser_from("cond { give 1 }");
        let while_node = while_expr.parse_while_expr(vec![]);
        assert!(contains_kind(&while_node, NodeKind::Block));

        let mut each_expr = parser_from("item in items { give item }");
        let each_node = each_expr.parse_each_expr(vec![]);
        assert!(contains_kind(&each_node, NodeKind::Block));
    }

    #[test]
    fn test_parse_helpers_cover_close_brace_attribute_paths() {
        let shape = parse_test("shape Point { x: i32 }");
        assert_eq!(shape.kind, NodeKind::ShapeDecl);

        let ward = parse_test("ward Core { forge helper() { give } }");
        assert_eq!(ward.kind, NodeKind::WardDecl);

        let weave = parse_test("weave Renderable { forge render(self) { give } }");
        assert_eq!(weave.kind, NodeKind::WeaveDecl);

        let mut branch = parser_from("value { _ => 1 }");
        assert_eq!(branch.parse_branch_expr(vec![]).kind, NodeKind::BranchExpr);

        let mut attr = parser_from("#[bench]");
        assert_eq!(attr.parse_attribute().kind, NodeKind::Attribute);
    }

    #[test]
    fn test_parse_helpers_cover_early_return_paths_without_braces() {
        assert_eq!(parse_test("shape Point").kind, NodeKind::ShapeDecl);
        assert_eq!(parse_test("ward Core").kind, NodeKind::WardDecl);
        assert_eq!(parse_test("weave Renderable").kind, NodeKind::WeaveDecl);

        let mut branch = parser_from("value");
        assert_eq!(branch.parse_branch_expr(vec![]).kind, NodeKind::BranchExpr);

        let mut attr = parser_from("# bare");
        assert_eq!(attr.parse_attribute().kind, NodeKind::Attribute);
    }

    #[test]
    fn test_parse_macro_decl_without_param_delimiters() {
        let node = parse_test("macro noop");
        assert_eq!(node.kind, NodeKind::MacroDecl);
    }

    #[test]
    fn test_progress_helpers_advance_parser_when_stalled() {
        let span = izel_span::Span::dummy();

        let mut parser = Parser::new(
            vec![
                Token::new(TokenKind::Ident, span),
                Token::new(TokenKind::Eof, span),
            ],
            String::new(),
        );
        parser.ensure_progress(0);
        assert_eq!(parser.pos, 1);
        parser.ensure_progress(0);
        assert_eq!(parser.pos, 1);

        let mut parser2 = Parser::new(
            vec![
                Token::new(TokenKind::Ident, span),
                Token::new(TokenKind::Eof, span),
            ],
            String::new(),
        );
        parser2.ensure_progress_at_or_before(1);
        assert_eq!(parser2.pos, 1);
        parser2.ensure_progress_at_or_before(0);
        assert_eq!(parser2.pos, 1);
    }

    #[test]
    fn test_parse_missing_token_recovery_paths_for_remaining_lines() {
        let snippets = [
            "draw ;",
            "macro ;",
            "echo x ;",
            "ward ;",
            "shape ;",
            "scroll ;",
            "impl ;",
            "forge f(x: i32 = 1 ; ) {}",
            "forge f() ! { ; }",
            "forge f() { x = 1 }",
            "forge f() { given true ; }",
            "forge f() { given true {} else ; }",
            "forge f() { branch x { 1 => 2 ; }",
            "forge f() { loop ; }",
            "forge f() { each x y {} }",
            "forge f() { bind ; }",
            "forge f() { bind : i32 = 1; }",
            "forge f() { let (a, b) = 1; }",
            "forge f() { let [..;] = 1; }",
            "forge f() { let [1, 2 ; = 1; }",
            "forge f() { let Foo { ; } = 1; }",
            "forge f() { let Foo { a ; = 1; }",
            "forge f() { let Foo(a ; = 1; }",
            "forge f() { let _ ; = 1; }",
            "forge f() { match x { Foo(a ; => 1 } }",
            "forge f() { [1, 2 ; }",
            "forge f() { @; forge g() {} }",
            "forge f() { #[;] forge g() {} }",
            "type = i32;",
            "forge f() { branch x { .123 => 1 } }",
            "forge f() { branch x { (1, 2 ; => 1 } }",
            "forge f() { branch x { Foo::123 => 1 } }",
            "forge f() { branch x { Foo { a: 1 ; => 1 } }",
            "dual ;",
            "macro m($123) {}",
            "forge f() { branch x { 1 => 2",
            "forge f() { let = 1; }",
            "forge f() { let x: i32 = 1; }",
            "forge f() { |x }",
            "@123 forge f() {}",
            "#[123] forge f() {}",
            "forge f<T: 123>() {}",
            "static = 1;",
            "static X = 1;",
            "forge f() { bind |x",
        ];

        for src in snippets {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut tokens = Vec::new();
            loop {
                let tok = lexer.next_token();
                let is_eof = tok.kind == TokenKind::Eof;
                tokens.push(tok);
                if is_eof {
                    break;
                }
            }
            let mut parser = Parser::new(tokens, src.to_string());
            let _ = parser.parse_source_file();
        }

        // Direct helper calls for pattern/bind/effect/attr edge cases
        let mut p_pat = Parser::new(vec![], "".to_string());
        let _ = p_pat.parse_pattern();
        for pat_src in ["~ ;", "Foo { a: 1"] {
            let mut lexer = izel_lexer::Lexer::new(pat_src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let tok = lexer.next_token();
                let is_eof = tok.kind == TokenKind::Eof;
                toks.push(tok);
                if is_eof {
                    break;
                }
            }
            let mut p = Parser::new(toks, pat_src.to_string());
            let _ = p.parse_pattern();
        }

        let mut p_bind = Parser::new(vec![], "".to_string());
        let _ = p_bind.parse_bind_expr(vec![]);

        let mut p_eff = Parser::new(vec![], "".to_string());
        let _ = p_eff.parse_effects();

        let mut p_attr = Parser::new(vec![], "".to_string());
        let _ = p_attr.parse_attribute();

        let mut p_param = Parser::new(vec![], "".to_string());
        let _ = p_param.parse_param();

        for ty_src in ["[i32]", "[i32; 4]", "[i32", "&[i32]", "&~[i32]"] {
            let mut lexer = izel_lexer::Lexer::new(ty_src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let tok = lexer.next_token();
                let is_eof = tok.kind == TokenKind::Eof;
                toks.push(tok);
                if is_eof {
                    break;
                }
            }
            let mut p = Parser::new(toks, ty_src.to_string());
            let node = p.parse_type();
            assert!(!node.children.is_empty());
        }
    }

    #[test]
    fn test_empty_braced_blocks_preserve_following_decls() {
        let src = r#"
shape EmptyShape {
}
scroll EmptyScroll {
}
shape impl EmptyShape {
}
ward EmptyWard {
}
dual shape EmptyDual {
}
weave EmptyWeave {
}
bridge "C" {
}
forge main() -> i32 {
    let x = 1;
    let y = branch x {
    };
    give 0;
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let mut parser = Parser::new(tokens, src.to_string());
        let root = parser.parse_source_file();
        let has_main = root.children.iter().any(|el| {
            if let SyntaxElement::Node(n) = el {
                n.kind == NodeKind::ForgeDecl
            } else {
                false
            }
        });
        assert!(
            has_main,
            "forge main() must not be swallowed by empty braces"
        );
    }

    #[test]
    fn test_parse_generic_args_leading_whitespace() {
        let src = "forge f(x: Foo< &i64, *i64, ?i64 >) -> i64 { return 0 }";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let mut parser = Parser::new(tokens, src.to_string());
        let root = parser.parse_source_file();
        fn collect_generic_arg_kinds(node: &SyntaxNode, out: &mut Vec<NodeKind>) {
            if node.kind == NodeKind::GenericArg {
                for el in &node.children {
                    if let SyntaxElement::Node(child) = el {
                        out.push(child.kind);
                    }
                }
            }
            for el in &node.children {
                if let SyntaxElement::Node(child) = el {
                    collect_generic_arg_kinds(child, out);
                }
            }
        }
        let mut arg_kinds = Vec::new();
        collect_generic_arg_kinds(&root, &mut arg_kinds);
        assert_eq!(
            arg_kinds,
            vec![
                NodeKind::PointerType,
                NodeKind::PointerType,
                NodeKind::OptionalType
            ]
        );
    }

    #[test]
    fn test_return_type_does_not_steal_function_effect_annotation() {
        let src = "forge f() -> void !io { give 0 }";
        let mut lexer = izel_lexer::lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let mut parser = Parser::new(tokens, src.to_string());
        let root = parser.parse_source_file();
        let has_error = root
            .children
            .iter()
            .any(|c| matches!(c, SyntaxElement::Node(n) if n.kind == NodeKind::Error));
        assert!(!has_error, "unexpected Error node in CST: {:#?}", root);
        let forge = root
            .children
            .iter()
            .find_map(|c| match c {
                SyntaxElement::Node(n) if n.kind == NodeKind::ForgeDecl => Some(n),
                _ => None,
            })
            .expect("expected ForgeDecl");
        let has_effect = forge
            .children
            .iter()
            .any(|c| matches!(c, SyntaxElement::Node(n) if n.kind == NodeKind::Effect));
        let has_block = forge
            .children
            .iter()
            .any(|c| matches!(c, SyntaxElement::Node(n) if n.kind == NodeKind::Block));
        assert!(has_effect, "expected NodeKind::Effect on ForgeDecl");
        assert!(has_block, "expected NodeKind::Block on ForgeDecl");
    }

    #[test]
    fn test_nested_generic_types_qualified_paths_and_pkg_whitespace() {
        let src = "pkg( core::io ) forge f(a: Vec<Vec<i32>>, b: std::Vec<Option<i32>>, c: Foo <i32>) -> i32 { give 0 }";
        let mut lexer = izel_lexer::lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let mut parser = Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let debug = format!("{cst:?}");
        assert!(
            !debug.contains("Error"),
            "unexpected Error node in CST: {debug}"
        );
        assert!(
            debug.contains("GenericArgs"),
            "missing GenericArgs: {debug}"
        );
        assert!(
            debug.contains("PathExpr"),
            "missing PathExpr for std::Vec: {debug}"
        );
    }

    #[test]
    fn bare_void_give_does_not_consume_closing_brace() {
        let src = "forge a(x: int) { given x == 0 { give } } forge b() -> int { give 1 }";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let done = t.kind == TokenKind::Eof;
            tokens.push(t);
            if done {
                break;
            }
        }
        let mut parser = Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let forge_count = cst
            .children
            .iter()
            .filter(|c| matches!(c, SyntaxElement::Node(n) if n.kind == NodeKind::ForgeDecl))
            .count();
        assert_eq!(
            forge_count, 2,
            "both forges should parse after bare void give"
        );
    }

    #[test]
    fn bare_void_give_handles_semicolon_eof_newline_and_stmt_keywords() {
        fn parse_src(src: &str) -> SyntaxNode {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut tokens = Vec::new();
            loop {
                let t = lexer.next_token();
                let done = t.kind == TokenKind::Eof;
                tokens.push(t);
                if done {
                    break;
                }
            }
            let mut parser = Parser::new(tokens, src.to_string());
            parser.parse_source_file()
        }

        fn find_give_nodes(node: &SyntaxNode, out: &mut Vec<usize>) {
            if node.kind == NodeKind::GiveStmt {
                let expr_nodes = node
                    .children
                    .iter()
                    .filter(|el| matches!(el, SyntaxElement::Node(_)))
                    .count();
                out.push(expr_nodes);
            }
            for child in &node.children {
                if let SyntaxElement::Node(n) = child {
                    find_give_nodes(n, out);
                }
            }
        }

        // 1. give;
        let tree_semi = parse_src("forge a() { give; } forge b() -> int { give 1 }");
        let forges_semi = tree_semi
            .children
            .iter()
            .filter(|el| matches!(el, SyntaxElement::Node(n) if n.kind == NodeKind::ForgeDecl))
            .count();
        assert_eq!(forges_semi, 2);
        let mut semi_counts = Vec::new();
        find_give_nodes(&tree_semi, &mut semi_counts);
        assert_eq!(semi_counts, vec![0, 1]);

        // 2. give at EOF
        let tree_eof = parse_src("forge a() { give");
        let mut eof_counts = Vec::new();
        find_give_nodes(&tree_eof, &mut eof_counts);
        assert_eq!(eof_counts, vec![0]);

        // 3. give followed by newline + expression stmt (must NOT absorb foo())
        let tree_nl = parse_src("forge a() {\n    give\n    foo()\n}\n");
        let mut nl_counts = Vec::new();
        find_give_nodes(&tree_nl, &mut nl_counts);
        assert_eq!(nl_counts, vec![0]);

        // 4. give followed by let stmt on same line (recovery)
        let tree_kw = parse_src("forge a() { give let x = 1 } forge b() -> int { give 2 }");
        let forges_kw = tree_kw
            .children
            .iter()
            .filter(|el| matches!(el, SyntaxElement::Node(n) if n.kind == NodeKind::ForgeDecl))
            .count();
        assert_eq!(forges_kw, 2);
        let mut kw_counts = Vec::new();
        find_give_nodes(&tree_kw, &mut kw_counts);
        assert_eq!(kw_counts, vec![0, 1]);

        // 5. give bind |x| x + 1 must still parse bind closure as the return expression
        let tree_bind = parse_src("forge make_adder() { give bind |x| x + 1 }");
        let mut bind_counts = Vec::new();
        find_give_nodes(&tree_bind, &mut bind_counts);
        assert_eq!(bind_counts, vec![1]);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0292_coverage_tests {
    use super::*;
    use crate::cst::{NodeKind, SyntaxElement, SyntaxNode};

    fn parse_str(src: &str) -> SyntaxNode {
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
        let mut parser = Parser::new(tokens, src.to_string());
        parser.parse_source_file()
    }

    #[test]
    fn test_v0292_cst_eval_and_depth_guards() {
        // cst.rs line 108: SyntaxNode::span() with an empty child SyntaxNode
        let empty_child = SyntaxNode::new(NodeKind::Error, vec![]);
        let parent = SyntaxNode::new(NodeKind::Error, vec![SyntaxElement::Node(empty_child)]);
        let _ = parent.span();

        // eval.rs lines 43, 46: bool true/false const eval
        let empty_ctx = std::collections::HashMap::new();
        assert_eq!(
            crate::eval::eval_expr(
                &crate::ast::Expr::Literal(crate::ast::Literal::Bool(true)),
                &empty_ctx
            ),
            crate::eval::ConstValue::Bool(true)
        );
        assert_eq!(
            crate::eval::eval_expr(
                &crate::ast::Expr::Literal(crate::ast::Literal::Bool(false)),
                &empty_ctx
            ),
            crate::eval::ConstValue::Bool(false)
        );

        // Deeply nested expressions (>260 parens) to hit expr.rs lines 56-60
        let deep_expr = format!(
            "forge f() {{ let x = {}1{} }}",
            "(".repeat(270),
            ")".repeat(270)
        );
        let _ = parse_str(&deep_expr);
        // Deeply nested expressions ending in EOF to hit expr.rs line 60
        let deep_eof = format!("forge f() {{ let x = {}", "(".repeat(270));
        let _ = parse_str(&deep_eof);

        // Deeply nested types (>260) to hit lib.rs type depth guard
        let deep_ty = format!("forge f(x: {}i32{}) {{}}", "[".repeat(270), "]".repeat(270));
        let _ = parse_str(&deep_ty);

        // Deeply nested blocks (>260) to hit lib.rs block/stmt depth guard
        let deep_blk = format!("forge f() {}", "{ ".repeat(270));
        let _ = parse_str(&deep_blk);

        // Deeply nested patterns (>260) to hit lib.rs pattern depth guard
        let deep_pat = format!(
            "forge f(x: i32) {{ seek x {{ {}0{} => 1 }} }}",
            "(".repeat(270),
            ")".repeat(270)
        );
        let _ = parse_str(&deep_pat);
    }

    #[test]
    fn test_v0292_eval_short_circuit_and_parser_depth_limits() {
        use crate::ast::{BinaryOp, Expr, Literal};
        use crate::eval::{eval_expr, ConstValue};
        use crate::expr::Precedence;
        use std::collections::HashMap;
        let lex_all = |src: &str| {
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
            tokens
        };
        let dummy = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(0),
            izel_span::SourceId(0),
        );
        let env = HashMap::new();
        let and_short = Expr::Binary(
            BinaryOp::And,
            Box::new(Expr::Literal(Literal::Bool(false))),
            Box::new(Expr::Ident("unknown_rhs".into(), dummy)),
        );
        assert_eq!(eval_expr(&and_short, &env), ConstValue::Bool(false));
        let or_short = Expr::Binary(
            BinaryOp::Or,
            Box::new(Expr::Literal(Literal::Bool(true))),
            Box::new(Expr::Ident("unknown_rhs".into(), dummy)),
        );
        assert_eq!(eval_expr(&or_short, &env), ConstValue::Bool(true));

        let depth = MAX_PARSER_RECURSION_DEPTH + 4;
        let deep_blocks = format!(
            "forge f() {{ {} {} }}",
            "{ ".repeat(depth),
            "} ".repeat(depth)
        );
        let _ = Parser::new(lex_all(&deep_blocks), deep_blocks.clone()).parse_source_file();

        let deep_types = format!(
            "forge f(x: {}Int{}) {{}}",
            "List<".repeat(depth),
            ">".repeat(depth)
        );
        let _ = Parser::new(lex_all(&deep_types), deep_types.clone()).parse_source_file();

        let deep_given = format!(
            "forge f() {{ {} 1 {} }}",
            "given true { ".repeat(depth),
            "} ".repeat(depth)
        );
        let _ = Parser::new(lex_all(&deep_given), deep_given.clone()).parse_source_file();

        let mut p_eof = Parser::new(lex_all(""), String::new());
        p_eof.recursion_depth = MAX_PARSER_RECURSION_DEPTH;
        let _ = p_eof.parse_expr(Precedence::None);
        let _ = p_eof.parse_stmt();

        let trivia_src =
            "forge f() { /* c */ { let x = 1; } branch x { /* p */ A::B => 1, _ => 2 }; }";
        let _ = Parser::new(lex_all(trivia_src), trivia_src.to_string()).parse_source_file();
    }

    #[test]
    fn test_v0292_parser_depth_limit_decl_stmt_type_and_eof() {
        let src = "forge a() {}";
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
        // Depth-limit parse_decl (L51-55)
        let mut p1 = Parser::new(toks.clone(), src.to_string());
        p1.recursion_depth = 1000;
        let _ = p1.parse_decl();

        // Depth-limit parse_stmt (L395-399)
        let mut p2 = Parser::new(toks.clone(), src.to_string());
        p2.recursion_depth = 1000;
        let _ = p2.parse_stmt();

        // Depth-limit parse_type (L1176)
        let mut p3 = Parser::new(toks, src.to_string());
        p3.recursion_depth = 1000;
        let _ = p3.parse_type();
    }

    #[test]
    fn parser_edge_branches_depth_eof_raw_effects_and_paths() {
        let lex_all = |src: &str| {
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
            toks
        };

        // Depth limit at EOF (hits current_kind() != Eof false branch) and non-EOF for parse_pattern
        let eof_toks = lex_all("");
        for f in [
            Parser::parse_decl as fn(&mut Parser) -> SyntaxNode,
            Parser::parse_pattern,
            Parser::parse_stmt,
            Parser::parse_type,
        ] {
            let mut p = Parser::new(eof_toks.clone(), String::new());
            p.recursion_depth = MAX_PARSER_RECURSION_DEPTH;
            let _ = f(&mut p);
        }
        let non_eof = lex_all("x");
        let mut pp = Parser::new(non_eof, "x".to_string());
        pp.recursion_depth = MAX_PARSER_RECURSION_DEPTH;
        let _ = pp.parse_pattern();

        // Leading trivia before raw expr, path with trailing :: non-ident, !pure effect, unclosed blocks/impls
        for src in [
            "forge f() {   raw { 1 } }",
            "forge f() -> Foo::123 { 1 }",
            "forge f() !pure { 1 }",
            "impl Foo",
            "impl Foo {",
            "shape S {",
            "forge f(",
            "match x { 1 =>",
            "pkg(foo",
            "bridge \"C\" { forge f();",
            "weave A : B +",
            "weave A : { }",
            "forge f() ->   raw { 1 }",
            "forge f() -> i64 !pure { 1 }",
            "forge f2() !pure -> i64 { 1 }",
            "forge f3(a: /* c */ raw i32) {}",
        ] {
            let toks = lex_all(src);
            let mut p = Parser::new(toks, src.to_string());
            let _ = p.parse_source_file();
        }
        // parse_block at max recursion depth when at Eof (L1173 false branch)
        let mut peof = Parser::new(lex_all(""), String::new());
        peof.recursion_depth = MAX_PARSER_RECURSION_DEPTH;
        let _ = peof.parse_block();
    }

    #[test]
    fn test_v0302_parser_unit_100_percent_coverage() {
        let lex_all = |src: &str| {
            let mut l = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut v = Vec::new();
            loop {
                let t = l.next_token();
                let is_eof = t.kind == TokenKind::Eof;
                v.push(t);
                if is_eof {
                    break;
                }
            }
            v
        };
        for src in [
            // Comments + leading trivia before statements/blocks/exprs (L681, L707, L1136, L1362)
            "// top comment\nforge main() {\n  // stmt comment\n  let ~x: i64 = 1;\n  /~ block comment ~/\n  { x }\n}\n",
            // Generic forge, impl Trait for Type, weave with generics, shape fields, choice variants (L340, L369, L600-618, L798, L1011)
            "shape Box<T> { val: T, tag: i64, }\nchoice Opt<T> { Some(T), Named { v: T, }, None, }\nweave Show<T> { forge show(self) -> str; }\nimpl<T> Show<T> for Box<T> { forge show(self) -> str { \"ok\" } }\n",
            // Const/static with name, type, missing =, missing name (L169, L173, L1321-1339)
            "const C: i64 = 42;\nconst C2;\nstatic ~S: i64 = 1;\nstatic S2;\n",
            // Macro with brace body (L244-254)
            "macro m(a, b) { a + b }\n",
            // Unclosed delimiters & missing tokens across items/blocks/fields/params/enums/patterns/args
            "pkg(crate) forge f() -> i64 { 1 }",
            "pkg(",
            "forge",
            "forge f",
            "forge f(a: i64",
            "forge f(a: i64, b: i64)",
            "shape S { a: i64",
            "shape S { a",
            "shape S { : i64 }",
            "choice E { A { x: i64",
            "choice E { B(i64",
            "choice E { C,",
            "weave W { forge f();",
            "impl Foo { forge f() {}",
            "forge f() { let ~x: i64 = 1; let y; let ; }",
            "forge f() { branch x { 1 => 2, _ => 3 } }",
            "forge f() -> i64 !pure { 1 }",
            "forge f() !io + !pure { 1 }",
            "forge f() { let _ = (1, 2; let _ = [1, 2; }",
            "forge f() { let _ = foo(1, 2; }",
            "@attr(1, 2\nforge f() {}",
            "@attr(1, 2) forge f() {}",
            "macro m(a",
            "macro m",
            "forge f() { return 1; }",
            "forge f() {   return 1; }",
            "forge f() {   { 1 } }",
            "bridge \"C\" { forge c_fn(a: i64) -> i64; }",
            "bridge \"C\" { forge c_fn(a: i64) -> i64 }",
            "draw std/io;",
            "draw std/io",
            "forge f() { let a = 1;   a }",
        ] {
            let toks = lex_all(src);
            let mut p = Parser::new(toks, src.to_string());
            let _ = p.parse_source_file();
        }
        // expr.rs uncovered paths: macro with space before !, bracket macro, unclosed macro, x?.1, seek catch without name
        for esrc in [
            "forge f() { let _ = foo ! (1); }",
            "forge f() { let _ = foo![1, 2]; }",
            "forge f() { let _ = foo![1",
            "forge f() { let _ = x?.1; }",
            "forge f() { let _ = x.1; }",
            "forge f() { seek { 1 } catch { 2 } }",
        ] {
            let mut p = Parser::new(lex_all(esrc), esrc.to_string());
            let _ = p.parse_source_file();
        }
        // expr.rs recursion limit with non-Eof and Eof
        let mut p_rec = Parser::new(lex_all("1"), "1".to_string());
        p_rec.recursion_depth = MAX_PARSER_RECURSION_DEPTH;
        let _ = p_rec.parse_expr(crate::expr::Precedence::None);
        let mut p_rec_eof = Parser::new(vec![], String::new());
        p_rec_eof.recursion_depth = MAX_PARSER_RECURSION_DEPTH;
        let _ = p_rec_eof.parse_expr(crate::expr::Precedence::None);

        // peek_non_trivia_kind reaching Eof when tokens is empty (L639, L645)
        let p_empty = Parser::new(vec![], String::new());
        let _ = p_empty.peek_non_trivia_kind();

        // eval.rs uncovered unit paths (L30, L43, L46, L70, L96, L122, L140)
        {
            use crate::ast::{BinaryOp, Block, Expr, Literal, UnaryOp};
            use crate::eval::{eval_expr, ConstValue};
            use std::collections::HashMap;
            let ctx = HashMap::new();
            let b_true = Expr::Literal(Literal::Bool(true));
            let b_false = Expr::Literal(Literal::Bool(false));
            let i5 = Expr::Literal(Literal::Int(5));
            let i3 = Expr::Literal(Literal::Int(3));
            let f1 = Expr::Literal(Literal::Float(1.5));
            let f2 = Expr::Literal(Literal::Float(2.5));
            let s1 = Expr::Literal(Literal::Str("a".to_string()));
            let s2 = Expr::Literal(Literal::Str("b".to_string()));
            let given_true = Expr::Given {
                cond: Box::new(b_true.clone()),
                then_block: Block {
                    stmts: vec![],
                    expr: Some(Box::new(i5.clone())),
                    span: izel_span::Span::new(
                        izel_span::BytePos(0),
                        izel_span::BytePos(0),
                        izel_span::SourceId(0),
                    ),
                },
                else_expr: None,
            };
            assert_eq!(eval_expr(&given_true, &ctx), ConstValue::Int(5));
            assert_eq!(
                eval_expr(
                    &Expr::Binary(
                        BinaryOp::And,
                        Box::new(b_false.clone()),
                        Box::new(b_true.clone())
                    ),
                    &ctx
                ),
                ConstValue::Bool(false)
            );
            assert_eq!(
                eval_expr(
                    &Expr::Binary(
                        BinaryOp::Or,
                        Box::new(b_true.clone()),
                        Box::new(b_false.clone())
                    ),
                    &ctx
                ),
                ConstValue::Bool(true)
            );
            assert_eq!(
                eval_expr(
                    &Expr::Binary(
                        BinaryOp::And,
                        Box::new(b_true.clone()),
                        Box::new(b_true.clone())
                    ),
                    &ctx
                ),
                ConstValue::Bool(true)
            );
            assert_eq!(
                eval_expr(
                    &Expr::Binary(
                        BinaryOp::Or,
                        Box::new(b_false.clone()),
                        Box::new(b_false.clone())
                    ),
                    &ctx
                ),
                ConstValue::Bool(false)
            );
            assert_eq!(
                eval_expr(
                    &Expr::Binary(BinaryOp::BitAnd, Box::new(i5.clone()), Box::new(i3.clone())),
                    &ctx
                ),
                ConstValue::Int(1)
            );
            assert_eq!(
                eval_expr(
                    &Expr::Binary(BinaryOp::Add, Box::new(f1), Box::new(f2)),
                    &ctx
                ),
                ConstValue::Float(4.0)
            );
            assert_eq!(
                eval_expr(
                    &Expr::Binary(BinaryOp::Add, Box::new(s1), Box::new(s2)),
                    &ctx
                ),
                ConstValue::String("ab".to_string())
            );
            assert_eq!(
                eval_expr(&Expr::Unary(UnaryOp::BitNot, Box::new(i5)), &ctx),
                ConstValue::Int(!5)
            );
        }
    }

    #[test]
    fn wave7_parser_raw_type_trivia_and_pure_effect() {
        for src in [
            "forge f(x: /* lead */ raw) -> i64 { give 0 }",
            "forge g() -> i64 !pure { give 1 }",
            "forge h() -> i64 { give\n 2 }",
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
            let mut parser = Parser::new(toks, src.to_string());
            let root = parser.parse_source_file();
            assert!(!root.children.is_empty());
        }
    }

    #[test]
    fn wave8_unit_parser_lib_and_expr_closure() {
        let mut empty_p = Parser::new(vec![], String::new());
        let _ = empty_p.parse_source_file();
        let cases = [
            "forge f() { let a = foo ! [ 1",
            "forge f() { let a = x::123; let b = y?.123; }",
            "pkg forge f() {}",
            "type = i64",
            "bridge \"C\" {}",
            "scroll S { A { x: i64",
            "scroll S { A(i64",
            "scroll S { A }",
            "scroll S { A, B }",
            "forge f(x:  raw { 1 }) {}",
            "type T = a::123",
            "shape { x: i64 }",
            "weave W : A",
            "shape S<T",
            "type T = Box<i64",
            "forge f() -> i64 !pure { 1 }",
            "#[attr(1",
        ];
        for src in cases {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut tokens = Vec::new();
            loop {
                let tok = lexer.next_token();
                let eof = tok.kind == TokenKind::Eof;
                tokens.push(tok);
                if eof {
                    break;
                }
            }
            let mut p = Parser::new(tokens, src.to_string());
            let _ = p.parse_source_file();
        }
    }

    #[test]
    fn test_w11d_bridge_and_enum_variants() {
        for src in [
            r#"bridge "C" { forge ext_fn(x: i32) -> i32; }"#,
            r#"bridge { forge ext_fn2(); }"#,
            r#"form Shape { Circle { radius: f64 }, Point(f64, f64), 123, }"#,
            r#"enum ShapeW11e { open Circle { radius: f64 }, Point(f64, f64), 123, }"#,
            r#"scroll ShapeW11f { open Circle { radius: f64 }, Point(f64, f64), 123, }"#,
        ] {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut tokens = Vec::new();
            loop {
                let tok = lexer.next_token();
                let eof = tok.kind == TokenKind::Eof;
                tokens.push(tok);
                if eof {
                    break;
                }
            }
            let mut p = Parser::new(tokens, src.to_string());
            let _ = p.parse_source_file();
        }
    }

    #[test]
    fn test_v032_parse_variant_struct_tuple_and_recovery() {
        let src = "scroll Mix { Circle { r: f64 }, Point(f64, f64), BadStruct { ; }, BadTuple(;) }";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut p = Parser::new(tokens, src.to_string());
        let root = p.parse_source_file();
        assert_eq!(root.kind, NodeKind::SourceFile);
    }

    #[test]
    fn parse_struct_pattern_with_field_colon_and_shorthand() {
        let src = "forge f(p: Point) -> int { branch p { Point { x, y: 10, _ } => x } }";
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
        let mut parser = super::Parser::new(tokens, src.to_string());
        let tree = parser.parse_source_file();
        let text = format!("{:?}", tree);
        assert!(
            text.contains("Colon"),
            "expected Colon token in struct pattern CST: {text}"
        );
    }

    #[test]
    fn test_v0550_struct_literal_only_after_ident_or_path_expr() {
        let src = "forge main() { let x = f() { a: 1 }; give x }";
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
        let cst = Parser::new(toks, src.to_string()).parse_source_file();
        fn has_struct_lit(n: &cst::SyntaxNode) -> bool {
            if n.kind == cst::NodeKind::StructLiteral {
                return true;
            }
            n.children.iter().any(|c| match c {
                cst::SyntaxElement::Node(ch) => has_struct_lit(ch),
                _ => false,
            })
        }
        assert!(
            !has_struct_lit(&cst),
            "call expression followed by block should not parse as StructLit"
        );
    }
    #[test]
    fn test_v0790_unterminated_literals_emit_error_node() {
        for src in [
            "forge f() { let a = \"unterminated; }",
            "forge f() { let a = `bad}interp`; }",
            "forge f() { let a = 'x\r'; }",
            "forge f() { let a = b'y\r'; }",
            "forge f() { let a = b\"unterminated; }",
        ] {
            let mut lx = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lx.next_token();
                let eof = t.kind == TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            let cst = Parser::new(toks, src.to_string()).parse_source_file();
            fn has_error_node(node: &SyntaxNode) -> bool {
                if node.kind == NodeKind::Error {
                    return true;
                }
                node.children.iter().any(|c| match c {
                    SyntaxElement::Node(n) => has_error_node(n),
                    _ => false,
                })
            }
            assert!(has_error_node(&cst), "expected NodeKind::Error for {src}");
        }
    }

    #[test]
    fn test_v0800_unterminated_string_in_bridge_and_pattern_emits_error_node() {
        for src in [
            r#"bridge "C { forge f() }"#,
            r#"forge main(x: str) { branch x { "unterm => 1 } }"#,
            r#"forge main(x: str) { branch x { $"unterm {a} => 1 } }"#,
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
            let cst = Parser::new(toks, src.to_string()).parse_source_file();
            fn has_error_node(node: &SyntaxNode) -> bool {
                if node.kind == NodeKind::Error {
                    return true;
                }
                node.children.iter().any(|c| match c {
                    SyntaxElement::Node(n) => has_error_node(n),
                    _ => false,
                })
            }
            assert!(has_error_node(&cst), "expected NodeKind::Error for {src}");
        }
    }

    #[test]
    fn test_v0810_pattern_char_byte_bytestr_literals() {
        fn has_error_node(node: &SyntaxNode) -> bool {
            if node.kind == NodeKind::Error {
                return true;
            }
            node.children.iter().any(|c| match c {
                SyntaxElement::Node(n) => has_error_node(n),
                _ => false,
            })
        }
        let parse = |src: &str| {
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
            Parser::new(toks, src.to_string()).parse_source_file()
        };
        for valid in [
            r#"forge main(c: char) { branch c { 'a' => 1, _ => 0 } }"#,
            r#"forge main(b: u8) { branch b { b'a' => 1, _ => 0 } }"#,
            r#"forge main(s: str) { branch s { b"ok" => 1, _ => 0 } }"#,
        ] {
            let cst = parse(valid);
            assert!(
                !has_error_node(&cst),
                "unexpected NodeKind::Error for {valid}"
            );
        }
        for invalid in [
            r#"forge main(c: char) { branch c { 'a => 1 } }"#,
            r#"forge main(b: u8) { branch b { b'a => 1 } }"#,
            r#"forge main(s: str) { branch s { b"unterm => 1 } }"#,
        ] {
            let cst = parse(invalid);
            assert!(
                has_error_node(&cst),
                "expected NodeKind::Error for {invalid}"
            );
        }
    }
    #[test]
    fn test_v0930_array_len_and_macro_generic_depth_and_progress() {
        let parse_str = |s: &str| {
            let mut lexer = izel_lexer::Lexer::new(s, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let tok = lexer.next_token();
                let eof = tok.kind == TokenKind::Eof;
                toks.push(tok);
                if eof {
                    break;
                }
            }
            Parser::new(toks, s.to_string()).parse_source_file()
        };
        let tree = parse_str("forge main() { keep x: Foo<[i32; 8 >> 1]> = a; }");
        let text = format!("{tree:?}");
        assert!(
            text.contains("BinaryExpr"),
            "expected shift expr in array len: {text}"
        );
        let tree2 = parse_str("forge main() { keep x: Foo<[i32; m!(8 >> 1)]> = a; }");
        let text2 = format!("{tree2:?}");
        assert!(
            text2.contains("MacroCall"),
            "expected MacroCall in array len: {text2}"
        );
        let tree3 = parse_str("forge main() { foo(1, 2); }");
        assert!(format!("{tree3:?}").contains("CallExpr"));

        // v0.94.0: const-generic expression Foo<N + 1>, array literals [1, 2] & [0; 4] & [], attr recovery
        let g_expr = parse_str("forge main() { let x: Foo<N + 1> = a; }");
        assert!(format!("{g_expr:?}").contains("BinaryExpr"));
        let g_eof = parse_str("forge main() { let x: Foo<T");
        assert!(format!("{g_eof:?}").contains("GenericArgs"));
        let arr1 =
            parse_str("forge main() { let a = [1, 2, 3]; let b = [0; 4]; let c = []; let d = [1");
        let arr_dbg = format!("{arr1:?}");
        assert!(
            arr_dbg.contains("ArrayExpr"),
            "expected ArrayExpr: {arr_dbg}"
        );
        let attr_rec = parse_str("@foo(1, 2) #[bar(3, 4)] forge f() {}");
        assert!(format!("{attr_rec:?}").contains("Attribute"));
    }

    #[test]
    fn test_v0950_lt_followed_by_shl_not_generic() {
        let cst = parse_str("forge main(x: i32, y: i32) -> bool { give x < y << 1 }");
        let dbg = format!("{cst:?}");
        assert!(dbg.contains("BinaryExpr"), "expected BinaryExpr: {dbg}");
        assert!(
            !dbg.contains("GenericArgs"),
            "unexpected GenericArgs: {dbg}"
        );
    }

    #[test]
    fn test_v0950_array_trailing_comma_shl_generic_and_alpha_eq() {
        use crate::ast::{AlphaEq, Expr, Literal};

        let cst = parse_str("forge main() { let a = [1, 2,]; let x: Arr<N << 2> = a; }");
        let dbg = format!("{cst:?}");
        assert!(dbg.contains("ArrayExpr"), "expected ArrayExpr: {dbg}");
        assert!(dbg.contains("GenericArgs"), "expected GenericArgs: {dbg}");

        let arr_a = Expr::Array(vec![
            Expr::Literal(Literal::Int(1)),
            Expr::Literal(Literal::Int(2)),
        ]);
        let arr_b = Expr::Array(vec![
            Expr::Literal(Literal::Int(1)),
            Expr::Literal(Literal::Int(2)),
        ]);
        let arr_c = Expr::Array(vec![Expr::Literal(Literal::Int(1))]);
        let arr_d = Expr::Array(vec![
            Expr::Literal(Literal::Int(1)),
            Expr::Literal(Literal::Int(3)),
        ]);
        assert!(arr_a.alpha_eq(&arr_b));
        assert!(!arr_a.alpha_eq(&arr_c));
        assert!(!arr_a.alpha_eq(&arr_d));
    }

    #[test]
    fn test_v0970_generic_arg_shr_path_and_lt_cmp() {
        for src in [
            "forge f(x: Foo<N >> 1>) -> i32 { give 0 }",
            "forge f(x: Foo<a < b>) -> i32 { give 0 }",
            "forge f(x: Foo<M::C + 1>) -> i32 { give 0 }",
            "forge f(x: Vec<Vec<i32>>) -> i32 { give 0 }",
            "forge f(x: Foo<(a) < b>) -> i32 { give 0 }",
            "forge f(x: Foo<a < (b)>) -> i32 { give 0 }",
        ] {
            let cst = parse_str(src);
            assert!(!cst.children.is_empty(), "parsed: {src}");
        }
    }

    #[test]
    fn test_v0990_nested_generic_shr_and_shl_in_lt_cmp() {
        let cst = parse_str("forge main() { let x: Foo<Bar<N >> 1>> = 0; let y: Foo<A<B << 1>> = 0; let z = Bar<Vec<i32>> - 1; }");
        let dbg = format!("{:#?}", cst);
        assert!(
            dbg.contains("BinaryExpr"),
            "expected nested generic shift BinaryExpr in CST: {}",
            dbg
        );
        assert!(
            !dbg.contains("Error"),
            "unexpected Error node in CST: {}",
            dbg
        );

        let cst2 = parse_str("forge f() { let a: Foo<Bar<(1 + 2) >> 1>> = 0; let b: Foo<Bar<N >> (1 + 2)>> = 0; let c: Foo<Bar<X << 1 >> 1>> = 0; let d: Foo<Bar<A<i32>>, (1 < 2)> = 0; }");
        let dbg2 = format!("{:#?}", cst2);
        assert!(
            !dbg2.contains("Error"),
            "unexpected Error in cst2: {}",
            dbg2
        );
    }

    #[test]
    fn test_v0980_nested_generic_shr_and_paren_lt_cmp() {
        // Hit generic_arg_depth > 1 with `>>` inside expression parsing (expr.rs:96-97)
        // and `TokenKind::Lt` while `paren_depth > 0` in generic lookahead (lib.rs:1057).
        let _ = parse_str("forge f(x: Foo<Bar<a + b>>, y: Foo<a < (b < c)>) { let z = foo<bar<a + b>>(1); let w = foo<a < (b < c)>(1); }");

        // Covers expr.rs generic_arg_depth > 1 on >> (Bar<Vec<i32>> - 1)
        // and lib.rs is_lt_cmp_after_cur TokenKind::Lt with paren_depth > 0 (Foo<(a < b), c>)
        let r1 = parse_str("forge f() { let x = Bar<Vec<i32>> - 1; }");
        assert_eq!(r1.kind, crate::cst::NodeKind::SourceFile);

        let r2 = parse_str("forge f() { let x = Foo<(a < b), c>(); }");
        assert_eq!(r2.kind, crate::cst::NodeKind::SourceFile);
    }

    #[test]
    fn test_v0970_generic_arg_lookahead_edges() {
        let cases = [
            "forge f(x: Arr<N >> 1>, y: Arr<M::C + 1>) -> i32 { give 0; }",
            "forge f(x: Foo<A   ",
            "forge f(x: Foo<A::>, y: Foo<A::1>) -> i32 { give 0; }",
            "forge f(x: Foo<a < (b > c), d>, y: Foo<a < b>) -> i32 { give 0; }",
            "forge f(x: Foo<a < b)) -> i32 { give 0; }",
            "forge f(x: Foo<a < b",
            "forge f(x: Foo<a < (b, c)>) -> i32 { give 0; }",
            "forge f(x: Foo<Map<K, V>>, y: Foo<Map<K, Vec<V>>, i32>) -> i32 { give 0; }",
            "forge f(x: Foo<a < b, c < d>) -> i32 { give 0; }",
            "forge f(x: Foo<a < (b; c)>, y: Foo<a < b;>) -> i32 { give 0; }",
            "forge f() -> i32 { let x = Bar<Vec<i32>> - 1; give 0; }",
        ];
        for src in cases {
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
            let _ = Parser::new(toks, src.to_string()).parse_source_file();
        }
    }

    #[test]
    fn test_v0990_has_closing_angles_and_shl_branches() {
        let lex_all = |code: &str| {
            let mut lex = izel_lexer::Lexer::new(code, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lex.next_token();
                let done = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if done {
                    break;
                }
            }
            toks
        };
        let check = |code: &str, needed: usize, expected: bool| {
            let toks = lex_all(code);
            let parser = Parser::new(toks, code.to_string());
            assert_eq!(
                parser.has_closing_angles_from(0, needed),
                expected,
                "case: {code} needed={needed}"
            );
        };
        check(")>", 1, false);
        check("(a; b) >", 1, true);
        check("a << b >", 1, true);
        check("a < b > >", 1, true);
        check("a <", 1, false);
        check("a ; >", 1, false);
        check("a >", 2, false);
        check("(a < b) >", 1, true);
        check("(a > b) >", 1, true);
        check("a { >", 1, false);
        check("(a { b }) >", 1, true);

        for code in [
            "forge f(x: Foo<a < b << c>) -> i32 { give 0; }",
            "forge f(x: Foo<a < b < c>) -> i32 { give 0; }",
        ] {
            let toks = lex_all(code);
            let _ = Parser::new(toks, code.to_string()).parse_source_file();
        }
    }

    #[test]
    fn test_v01000_shr_and_lt_cmp_bracket_and_inner_shr() {
        for code in [
            "forge f() { let x: Foo<a >> *p> = 0; }",
            "forge f() { let x: Foo<a >> &b> = 0; }",
            "forge f() { let x: Foo<a < b[0]> = 0; }",
            "forge f() { let x: Foo<a < b]> = 0; }",
            "forge f() { let x: Foo<a < b)> = 0; }",
            "forge f() { let x: Foo<a < (b)> = 0; }",
            "forge f() { let x: Foo<a < Bar<c >> 1>> = 0; }",
            "forge f() { let x: Foo<a < b << 1> = 0; }",
            "forge f() { let x: Foo<a < b;> = 0; }",
            "forge f() { let x: Foo<a < (b;)> = 0; }",
            "forge f() { let x: Foo<a < b;> = 0; let y = Foo<a < b;>(); }",
        ] {
            let _ = parse_str(code);
        }
    }

    #[test]
    fn test_v01010_has_closing_angles_split_depths_and_chained_shr() {
        for code in [
            "forge f() { let x: Foo<a >> b >> 1> = 0; }",
            "forge f() { let x: Foo<Bar<a >> 1>, b >> 2> = 0; }",
            "forge f() { let x: Foo<a >> b[0]> = 0; }",
            "forge f() { let x: Foo<a >> (b)> = 0; }",
            "forge f() { let x: Foo<a >> b]> = 0; }",
            "forge f() { let x: Foo<a >> b)> = 0; }",
            "forge f() { let x: Foo<a >> (b;)> = 0; }",
            "forge f() { let x: Foo<a >> b;> = 0; }",
            "forge f() { let x = a < Bar<c >> 1>(); }",
        ] {
            let tree = parse_str(code);
            assert_eq!(tree.kind, NodeKind::SourceFile, "failed root for {code}");
        }
        // Interleaved mismatched delimiters must stop angle lookahead cleanly.
        let p = crate::tests::parser_from("([b)>");
        assert!(!p.has_closing_angles_from(0, 1));
        // Adversarial unclosed chained >> must terminate quickly via memoization.
        let adv = format!("Foo<{}>", "a >> ".repeat(20));
        let p_adv = crate::tests::parser_from(&adv);
        assert!(!p_adv.has_closing_angles_from(2, 42));
    }
    #[test]
    fn test_v01140_zero_arg_bind_expr() {
        let src = "forge main() { let f = bind || 42; let g = bind || { give 1 } }";
        let root = crate::tests::parser_from(src).parse_source_file();
        let debug = format!("{:?}", root);
        assert!(debug.contains("BindExpr"));
        assert!(!debug.contains("Error"));
    }
}
