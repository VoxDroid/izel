use crate::cst::{NodeKind, SyntaxElement, SyntaxNode};
use crate::Parser;
use izel_lexer::TokenKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Precedence {
    None,
    Pipeline,   // |>
    Coalesce,   // ??
    LogicalOr,  // or
    LogicalAnd, // and
    Equality,   // == != is
    Comparison, // < > <= >=
    BitOr,      // |
    BitXor,     // ^
    BitAnd,     // &
    Shift,      // << >>
    Sum,        // + -
    Product,    // * / %
    Cast,       // as
    Unary,      // - not ~ * & &~
    Type,       // !
    Call,       // . () [] :: ? {
}

impl Precedence {
    pub fn from_kind(kind: TokenKind) -> Self {
        match kind {
            TokenKind::Pipe => Precedence::Pipeline,
            TokenKind::QuestionQuestion => Precedence::Coalesce,
            TokenKind::Or => Precedence::LogicalOr,
            TokenKind::And => Precedence::LogicalAnd,
            TokenKind::EqEq | TokenKind::NotEq | TokenKind::Is => Precedence::Equality,
            TokenKind::Lt | TokenKind::Gt | TokenKind::Le | TokenKind::Ge => Precedence::Comparison,
            TokenKind::Bar => Precedence::BitOr,
            TokenKind::Caret => Precedence::BitXor,
            TokenKind::Ampersand => Precedence::BitAnd,
            TokenKind::Plus | TokenKind::Minus => Precedence::Sum,
            TokenKind::Star | TokenKind::Slash | TokenKind::Percent => Precedence::Product,
            TokenKind::As => Precedence::Cast,
            TokenKind::Bang
            | TokenKind::Dot
            | TokenKind::OpenParen
            | TokenKind::OpenBracket
            | TokenKind::DoubleColon
            | TokenKind::OpenBrace
            | TokenKind::Question => Precedence::Call,
            _ => Precedence::None,
        }
    }
}

impl Parser {
    pub fn parse_expr(&mut self, min_precedence: Precedence) -> SyntaxNode {
        if self.recursion_depth >= crate::MAX_PARSER_RECURSION_DEPTH {
            if self.current_kind() != TokenKind::Eof {
                let tok = self.bump();
                return SyntaxNode::new(NodeKind::Error, vec![SyntaxElement::Token(tok)]);
            }
            return SyntaxNode::new(NodeKind::Error, vec![]);
        }
        self.recursion_depth += 1;
        let node = self.parse_expr_inner(min_precedence);
        self.recursion_depth -= 1;
        node
    }

    fn parse_expr_inner(&mut self, min_precedence: Precedence) -> SyntaxNode {
        let mut lhs = self.parse_primary();

        loop {
            // Skip trivia but we don't necessarily have a place to put it here
            // without changing the structure significantly.
            // Let's just peer at the next non-trivia token.
            let mut offset = 0;
            while let Some(t) = self.tokens.get(self.pos + offset) {
                if t.kind == TokenKind::Whitespace || t.kind == TokenKind::Comment {
                    offset += 1;
                } else {
                    break;
                }
            }

            let cur_tok = self.tokens.get(self.pos + offset);
            let kind = cur_tok.map(|t| t.kind).unwrap_or(TokenKind::Eof);
            let is_shift = cur_tok.is_some_and(|t| {
                let adjacent = matches!(t.kind, TokenKind::Lt | TokenKind::Gt)
                    && self
                        .tokens
                        .get(self.pos + offset + 1)
                        .is_some_and(|next| next.kind == t.kind && next.span.lo == t.span.hi);
                if !adjacent {
                    return false;
                }
                if self.generic_arg_depth > 0 && t.kind == TokenKind::Gt {
                    if self.generic_arg_depth > 1 {
                        return false;
                    }
                    let after_shr = self
                        .tokens
                        .get(self.pos + offset + 2..)
                        .and_then(|slice| {
                            slice.iter().find(|tok| {
                                !matches!(tok.kind, TokenKind::Whitespace | TokenKind::Comment)
                            })
                        })
                        .map(|tok| tok.kind);
                    matches!(
                        after_shr,
                        Some(
                            TokenKind::Int { .. }
                                | TokenKind::Float
                                | TokenKind::Ident
                                | TokenKind::OpenParen
                                | TokenKind::OpenBracket
                                | TokenKind::Minus
                                | TokenKind::Bang
                                | TokenKind::Tilde
                                | TokenKind::True
                                | TokenKind::False
                        )
                    )
                } else {
                    true
                }
            });
            let prec = if is_shift {
                Precedence::Shift
            } else {
                Precedence::from_kind(kind)
            };
            if self.generic_arg_depth > 0 && kind == TokenKind::Gt && !is_shift {
                break;
            }
            if kind == TokenKind::OpenBrace
                && (self.condition_expr_depth > 0
                    || !matches!(lhs.kind, NodeKind::Ident | NodeKind::PathExpr))
            {
                break;
            }
            if prec <= min_precedence {
                break;
            }

            // Preserve the trivia we skipped on the LHS node so CST stays lossless
            for _ in 0..offset {
                lhs.children.push(SyntaxElement::Token(self.bump()));
            }

            if kind == TokenKind::OpenParen {
                lhs = self.parse_call(lhs);
            } else if kind == TokenKind::OpenBracket {
                lhs = self.parse_index_expr(lhs);
            } else if kind == TokenKind::DoubleColon {
                lhs = self.parse_path_or_turbofish(lhs);
            } else if kind == TokenKind::OpenBrace {
                lhs = self.parse_struct_literal_expr(lhs);
            } else if kind == TokenKind::Question {
                lhs = self.parse_optional_chaining(lhs);
            } else if kind == TokenKind::Dot {
                lhs = self.parse_member_access(lhs);
            } else if kind == TokenKind::Bang {
                lhs = self.parse_postfix_bang(lhs);
            } else if kind == TokenKind::As {
                lhs = self.parse_cast_expr(lhs);
            } else {
                lhs = self.parse_binary(lhs, prec);
            }
        }

        lhs
    }

    fn parse_primary(&mut self) -> SyntaxNode {
        let mut children = self.eat_trivia();
        let kind = self.current_kind();
        match kind {
            TokenKind::Str { terminated: false }
            | TokenKind::InterpolatedStr { terminated: false }
            | TokenKind::Char { terminated: false }
            | TokenKind::Byte { terminated: false }
            | TokenKind::ByteStr { terminated: false } => {
                children.push(SyntaxElement::Token(self.bump()));
                SyntaxNode::new(NodeKind::Error, children)
            }
            TokenKind::Int { .. }
            | TokenKind::Float
            | TokenKind::Str { terminated: true }
            | TokenKind::InterpolatedStr { terminated: true }
            | TokenKind::Char { terminated: true }
            | TokenKind::Byte { terminated: true }
            | TokenKind::ByteStr { terminated: true }
            | TokenKind::True
            | TokenKind::False
            | TokenKind::Nil => {
                children.push(SyntaxElement::Token(self.bump()));
                SyntaxNode::new(NodeKind::Literal, children)
            }
            TokenKind::Ident | TokenKind::SelfKw | TokenKind::SelfType => {
                let token = self.bump();
                children.push(SyntaxElement::Token(token));

                let mut offset = 0;
                while self
                    .tokens
                    .get(self.pos + offset)
                    .is_some_and(|t| matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
                {
                    offset += 1;
                }

                if self
                    .tokens
                    .get(self.pos + offset)
                    .is_some_and(|next| next.kind == TokenKind::Bang)
                {
                    let mut after_bang_offset = offset + 1;
                    while self
                        .tokens
                        .get(self.pos + after_bang_offset)
                        .is_some_and(|next| {
                            matches!(next.kind, TokenKind::Whitespace | TokenKind::Comment)
                        })
                    {
                        after_bang_offset += 1;
                    }

                    let is_macro_invocation = self
                        .tokens
                        .get(self.pos + after_bang_offset)
                        .is_some_and(|next| {
                            matches!(next.kind, TokenKind::OpenParen | TokenKind::OpenBracket)
                        });

                    if is_macro_invocation {
                        for _ in 0..offset {
                            children.push(SyntaxElement::Token(self.bump()));
                        }

                        children.push(SyntaxElement::Token(self.bump())); // !
                        children.extend(self.eat_trivia());

                        let open = self.current_kind();
                        let close = if open == TokenKind::OpenParen {
                            TokenKind::CloseParen
                        } else {
                            TokenKind::CloseBracket
                        };

                        children.push(SyntaxElement::Token(self.bump()));
                        let saved_depth = self.generic_arg_depth;
                        self.generic_arg_depth = 0;
                        children.extend(self.eat_trivia());

                        while self.current_kind() != close && self.current_kind() != TokenKind::Eof
                        {
                            let start = self.pos;
                            let mut arg_children = self.eat_trivia();
                            arg_children
                                .push(SyntaxElement::Node(self.parse_expr(Precedence::None)));

                            children.push(SyntaxElement::Node(SyntaxNode::new(
                                NodeKind::Arg,
                                arg_children,
                            )));
                            children.extend(self.eat_trivia());

                            if self.current_kind() == TokenKind::Comma {
                                children.push(SyntaxElement::Token(self.bump()));
                                children.extend(self.eat_trivia());
                            }
                            self.ensure_progress(start);
                        }
                        self.generic_arg_depth = saved_depth;

                        if self.current_kind() == close {
                            children.push(SyntaxElement::Token(self.bump()));
                        }

                        return SyntaxNode::new(NodeKind::MacroCall, children);
                    }
                }

                SyntaxNode::new(NodeKind::Ident, children)
            }
            TokenKind::OpenParen => {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::CloseParen {
                    children.push(SyntaxElement::Token(self.bump()));
                    return SyntaxNode::new(NodeKind::ParenExpr, children);
                }
                let saved_depth = self.generic_arg_depth;
                self.generic_arg_depth = 0;
                children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                self.generic_arg_depth = saved_depth;
                children.extend(self.eat_trivia());
                if self.current_kind() == TokenKind::CloseParen {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                SyntaxNode::new(NodeKind::ParenExpr, children)
            }
            TokenKind::OpenBracket => {
                children.push(SyntaxElement::Token(self.bump()));
                let saved_depth = self.generic_arg_depth;
                self.generic_arg_depth = 0;
                children.extend(self.eat_trivia());
                if self.current_kind() != TokenKind::CloseBracket
                    && self.current_kind() != TokenKind::Eof
                {
                    children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                    children.extend(self.eat_trivia());
                    if self.current_kind() == TokenKind::Semicolon {
                        children.push(SyntaxElement::Token(self.bump()));
                        children.extend(self.eat_trivia());
                        if matches!(
                            self.current_kind(),
                            TokenKind::CloseBracket | TokenKind::Eof
                        ) {
                            children.push(SyntaxElement::Node(SyntaxNode::new(
                                NodeKind::Error,
                                vec![],
                            )));
                        } else {
                            children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                            children.extend(self.eat_trivia());
                        }
                        while self.current_kind() != TokenKind::CloseBracket
                            && self.current_kind() != TokenKind::Eof
                        {
                            children.push(SyntaxElement::Node(SyntaxNode::new(
                                NodeKind::Error,
                                vec![SyntaxElement::Token(self.bump())],
                            )));
                            children.extend(self.eat_trivia());
                        }
                    } else {
                        while self.current_kind() != TokenKind::CloseBracket
                            && self.current_kind() != TokenKind::Eof
                        {
                            if self.current_kind() == TokenKind::Comma {
                                children.push(SyntaxElement::Token(self.bump()));
                                children.extend(self.eat_trivia());
                                if self.current_kind() == TokenKind::CloseBracket {
                                    break;
                                }
                                children
                                    .push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
                                children.extend(self.eat_trivia());
                            } else {
                                children.push(SyntaxElement::Node(SyntaxNode::new(
                                    NodeKind::Error,
                                    vec![SyntaxElement::Token(self.bump())],
                                )));
                                children.extend(self.eat_trivia());
                            }
                        }
                    }
                }
                self.generic_arg_depth = saved_depth;
                if self.current_kind() == TokenKind::CloseBracket {
                    children.push(SyntaxElement::Token(self.bump()));
                }
                SyntaxNode::new(NodeKind::ArrayExpr, children)
            }
            TokenKind::Minus
            | TokenKind::Not
            | TokenKind::Bang
            | TokenKind::Tilde
            | TokenKind::Star
            | TokenKind::Tide
            | TokenKind::Ampersand
            | TokenKind::AmpersandTilde => {
                children.push(SyntaxElement::Token(self.bump()));
                children.push(SyntaxElement::Node(self.parse_expr(Precedence::Unary)));
                SyntaxNode::new(NodeKind::UnaryExpr, children)
            }
            TokenKind::Given => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_given_expr(children)
            }
            TokenKind::Branch => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_branch_expr(children)
            }
            TokenKind::Loop => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_loop_expr(children)
            }
            TokenKind::While => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_while_expr(children)
            }
            TokenKind::Each => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_each_expr(children)
            }
            TokenKind::Zone => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_zone_expr(children)
            }
            TokenKind::Bind => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_bind_expr(children)
            }
            TokenKind::Seek => {
                children.push(SyntaxElement::Token(self.bump()));
                self.parse_seek_expr(children)
            }
            TokenKind::Raw => self.parse_raw_expr(),
            TokenKind::Break => {
                children.push(SyntaxElement::Token(self.bump()));
                SyntaxNode::new(NodeKind::BreakExpr, children)
            }
            TokenKind::Next => {
                children.push(SyntaxElement::Token(self.bump()));
                SyntaxNode::new(NodeKind::NextExpr, children)
            }
            TokenKind::OpenBrace => self.parse_block(),
            _ => {
                children.push(SyntaxElement::Token(self.bump()));
                SyntaxNode::new(NodeKind::Error, children)
            }
        }
    }

    fn parse_binary(&mut self, lhs: SyntaxNode, prec: Precedence) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        if prec == Precedence::Shift {
            let first = self.bump();
            let second = self.bump();
            let shift_kind = if first.kind == TokenKind::Lt {
                TokenKind::Shl
            } else {
                TokenKind::Shr
            };
            let span = izel_span::Span::new(first.span.lo, second.span.hi, first.span.source_id);
            children.push(SyntaxElement::Token(izel_lexer::Token::new(
                shift_kind, span,
            )));
        } else {
            children.push(SyntaxElement::Token(self.bump())); // Operator
        }
        children.push(SyntaxElement::Node(self.parse_expr(prec)));
        SyntaxNode::new(NodeKind::BinaryExpr, children)
    }

    fn parse_cast_expr(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump())); // as
        children.push(SyntaxElement::Node(self.parse_type()));
        SyntaxNode::new(NodeKind::BinaryExpr, children)
    }

    fn parse_call(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump())); // (
        let saved_depth = self.generic_arg_depth;
        self.generic_arg_depth = 0;
        children.extend(self.eat_trivia().into_iter());
        while self.current_kind() != TokenKind::CloseParen && self.current_kind() != TokenKind::Eof
        {
            let start = self.pos;
            let mut arg_children = self.eat_trivia();

            // Check if it's a named argument: label : expr
            let mut is_named = false;
            if self.is_naming_ident() {
                let mut offset = 1;
                while self
                    .tokens
                    .get(self.pos + offset)
                    .is_some_and(|t| matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
                {
                    offset += 1;
                }
                is_named = self
                    .tokens
                    .get(self.pos + offset)
                    .is_some_and(|t| t.kind == TokenKind::Colon);
            }

            if is_named {
                arg_children.push(SyntaxElement::Token(self.bump())); // label
                arg_children.extend(self.eat_trivia());
                arg_children.push(SyntaxElement::Token(self.bump())); // :
                arg_children.extend(self.eat_trivia());
                arg_children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
            } else {
                arg_children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
            }

            children.push(SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Arg,
                arg_children,
            )));
            children.extend(self.eat_trivia().into_iter());
            if self.current_kind() == TokenKind::Comma {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia().into_iter());
            }
            self.ensure_progress(start);
        }
        self.generic_arg_depth = saved_depth;
        if self.current_kind() == TokenKind::CloseParen {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::CallExpr, children)
    }

    fn parse_path_or_turbofish(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump())); // ::
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Lt {
            children.push(SyntaxElement::Node(self.parse_generic_args()));
        } else if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // component
        }
        SyntaxNode::new(NodeKind::PathExpr, children)
    }

    fn parse_struct_literal_expr(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump()));
        let saved_depth = self.generic_arg_depth;
        self.generic_arg_depth = 0;
        children.extend(self.eat_trivia().into_iter());
        while self.current_kind() != TokenKind::CloseBrace && self.current_kind() != TokenKind::Eof
        {
            let start = self.pos;
            // simple field: expr
            children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
            children.extend(self.eat_trivia().into_iter());
            if self.current_kind() == TokenKind::Colon {
                children.push(SyntaxElement::Token(self.bump()));
                children.extend(self.eat_trivia().into_iter());
                children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
            }
            children.extend(self.eat_trivia().into_iter());
            if self.current_kind() == TokenKind::Comma {
                children.push(SyntaxElement::Token(self.bump()));
            }
            children.extend(self.eat_trivia().into_iter());
            self.ensure_progress(start);
        }
        self.generic_arg_depth = saved_depth;
        if self.current_kind() == TokenKind::CloseBrace {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::StructLiteral, children)
    }

    fn parse_index_expr(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump())); // [
        let saved_depth = self.generic_arg_depth;
        self.generic_arg_depth = 0;
        children.push(SyntaxElement::Node(self.parse_expr(Precedence::None)));
        self.generic_arg_depth = saved_depth;
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::CloseBracket {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::IndexExpr, children)
    }

    fn parse_member_access(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump())); // .
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump()));
        }
        SyntaxNode::new(NodeKind::MemberExpr, children)
    }

    pub(crate) fn parse_postfix_bang(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump())); // !

        let mut peek_trivia = Vec::new();
        let mut offset = 0;
        while let Some(t) = self
            .tokens
            .get(self.pos + offset)
            .filter(|t| matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
        {
            peek_trivia.push(SyntaxElement::Token(*t));
            offset += 1;
        }

        if self
            .tokens
            .get(self.pos + offset)
            .is_some_and(|t| t.kind == TokenKind::Or)
        {
            // Consume trivia and 'or'
            for _ in 0..offset {
                children.push(SyntaxElement::Token(self.bump()));
            }
            children.push(SyntaxElement::Token(self.bump())); // or

            // Parse the context expression
            let context_expr = self.parse_expr(Precedence::None);
            children.push(SyntaxElement::Node(context_expr));
        }

        SyntaxNode::new(NodeKind::CascadeExpr, children)
    }

    fn parse_optional_chaining(&mut self, lhs: SyntaxNode) -> SyntaxNode {
        let mut children = vec![SyntaxElement::Node(lhs)];
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Token(self.bump())); // ?
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Dot {
            children.push(SyntaxElement::Token(self.bump())); // .
            children.extend(self.eat_trivia());
            if self.is_naming_ident() {
                children.push(SyntaxElement::Token(self.bump()));
            }
        }
        SyntaxNode::new(NodeKind::MemberExpr, children)
    }

    pub fn parse_zone_expr(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        if self.is_naming_ident() {
            children.push(SyntaxElement::Token(self.bump())); // zone name
        }
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::OpenBrace {
            children.push(SyntaxElement::Node(self.parse_block()));
        }
        SyntaxNode::new(NodeKind::ZoneExpr, children)
    }

    pub fn parse_seek_expr(&mut self, mut children: Vec<SyntaxElement>) -> SyntaxNode {
        children.extend(self.eat_trivia());
        children.push(SyntaxElement::Node(self.parse_block()));
        children.extend(self.eat_trivia());
        if self.current_kind() == TokenKind::Catch {
            children.push(SyntaxElement::Token(self.bump()));
            children.extend(self.eat_trivia());
            if self.is_naming_ident() {
                children.push(SyntaxElement::Token(self.bump())); // error name
            }
            children.extend(self.eat_trivia());
            children.push(SyntaxElement::Node(self.parse_block()));
        }
        SyntaxNode::new(NodeKind::SeekExpr, children)
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_lexer::Lexer;

    fn parse_test_expr(src: &str, min_prec: Precedence) -> SyntaxNode {
        let source_id = izel_span::SourceId(0);
        let mut lexer = Lexer::new(src, source_id);
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            if t.kind == TokenKind::Eof {
                tokens.push(t);
                break;
            }
            tokens.push(t);
        }
        let mut parser = Parser::new(tokens, src.to_string());
        parser.parse_expr(min_prec)
    }

    #[test]
    fn test_parse_cascade_bang_only() {
        let node = parse_test_expr("foo!", Precedence::None);
        assert_eq!(node.kind, NodeKind::CascadeExpr);
        // Expect: expr, !
        assert_eq!(node.children.len(), 2);
    }

    #[test]
    fn test_parse_cascade_bang_or_msg() {
        let node = parse_test_expr("foo! or \"error\"", Precedence::None);
        assert_eq!(node.kind, NodeKind::CascadeExpr);
        // Exact layout depends on trivia handling, but it will have > 2 children
        assert!(node.children.len() > 2);
    }

    #[test]
    fn test_parse_macro_call_here() {
        let node = parse_test_expr("here!()", Precedence::None);
        assert_eq!(node.kind, NodeKind::MacroCall);
    }

    #[test]
    fn test_precedence_maps_bitwise_tokens() {
        assert_eq!(Precedence::from_kind(TokenKind::Caret), Precedence::BitXor);
        assert_eq!(
            Precedence::from_kind(TokenKind::Ampersand),
            Precedence::BitAnd
        );
    }

    #[test]
    fn test_parse_macro_call_with_whitespace_and_bracket_args() {
        let node = parse_test_expr("here ! [x, y]", Precedence::None);
        assert_eq!(node.kind, NodeKind::MacroCall);

        let arg_count = node
            .children
            .iter()
            .filter(|child| matches!(child, SyntaxElement::Node(n) if n.kind == NodeKind::Arg))
            .count();
        assert_eq!(arg_count, 2);
    }

    #[test]
    fn test_parse_ident_bang_without_macro_invocation() {
        let node = parse_test_expr("here!oops", Precedence::None);
        assert_eq!(node.kind, NodeKind::CascadeExpr);
    }

    #[test]
    fn test_parse_call_named_arg_path_and_struct_literal() {
        let call = parse_test_expr("f(label: 1, 2)", Precedence::None);
        assert_eq!(call.kind, NodeKind::CallExpr);

        let path = parse_test_expr("pkg::item", Precedence::None);
        assert_eq!(path.kind, NodeKind::PathExpr);

        let struct_lit = parse_test_expr("Point { x: 1, y: 2 }", Precedence::None);
        assert_eq!(struct_lit.kind, NodeKind::StructLiteral);
    }

    #[test]
    fn test_parse_macro_path_and_seek_catch_name_paths() {
        let macro_paren = parse_test_expr("here!(x)", Precedence::None);
        assert_eq!(macro_paren.kind, NodeKind::MacroCall);

        let macro_bracket = parse_test_expr("here![x]", Precedence::None);
        assert_eq!(macro_bracket.kind, NodeKind::MacroCall);

        let path_component = parse_test_expr("pkg::item", Precedence::None);
        assert_eq!(path_component.kind, NodeKind::PathExpr);
        assert!(path_component
            .children
            .iter()
            .any(|child| matches!(child, SyntaxElement::Token(t) if t.kind == TokenKind::Ident)));

        let seek_with_named_catch =
            parse_test_expr("seek { give 1 } catch err { give 2 }", Precedence::None);
        assert_eq!(seek_with_named_catch.kind, NodeKind::SeekExpr);
        assert!(seek_with_named_catch
            .children
            .iter()
            .any(|child| matches!(child, SyntaxElement::Token(t) if t.kind == TokenKind::Ident)));
    }

    #[test]
    fn test_parse_expr_recovery_and_missing_ident_paths() {
        for src in [
            "m!(1",
            "foo::",
            "foo.",
            "foo?.",
            "seek { 1 } catch { 2 }",
            "a[0",
        ] {
            let node = parse_test_expr(src, Precedence::None);
            assert!(!node.children.is_empty());
        }
    }

    #[test]
    fn test_v0540_path_naming_ident_and_struct_lit_recovery() {
        let src = "forge f() { let a = flow::next; let b = Foo { ) }; }";
        let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let done = t.kind == TokenKind::Eof;
            toks.push(t);
            if done {
                break;
            }
        }
        let cst = crate::Parser::new(toks, src.to_string()).parse_source_file();
        assert!(!cst.children.is_empty());
    }

    #[test]
    fn test_v0580_unary_cast_precedence_and_empty_parens() {
        let lex_all = |s: &str| {
            let mut lex = izel_lexer::Lexer::new(s, izel_span::SourceId(0));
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
        let mut p = Parser::new(lex_all("-x as i64"), "-x as i64".to_string());
        let e = p.parse_expr(Precedence::None);
        assert_eq!(e.kind, NodeKind::BinaryExpr);
        assert!(format!("{:?}", e.children[0]).contains("UnaryExpr"));

        let mut p2 = Parser::new(lex_all("()"), "()".to_string());
        let e2 = p2.parse_expr(Precedence::None);
        assert_eq!(e2.kind, NodeKind::ParenExpr);
        assert_eq!(e2.children.len(), 2);

        let src3 = "forge f(x: Arr<1 << 2>) {}";
        let cst3 = Parser::new(lex_all(src3), src3.to_string()).parse_source_file();
        assert!(!cst3.children.is_empty());
    }

    #[test]
    fn test_v0950_array_repeat_error_recovery_and_trailing_comma() {
        for src in ["[1; ]", "[1; 4, 5]", "[1; 4 5", "[1, 2,]"] {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let tok = lexer.next_token();
                let is_eof = tok.kind == TokenKind::Eof;
                toks.push(tok);
                if is_eof {
                    break;
                }
            }
            let mut p = Parser::new(toks, src.to_string());
            let node = p.parse_expr(Precedence::None);
            assert_eq!(node.kind, NodeKind::ArrayExpr, "src={src}");
        }
    }
}
