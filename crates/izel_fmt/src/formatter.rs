use izel_lexer::{Lexer, TokenKind};
use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
use izel_parser::Parser;
use izel_span::SourceId;

/// Formats the given Izel source string into a deterministically styled string.
pub fn format_source(source: &str) -> String {
    let mut lexer = Lexer::new(source, SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let token = lexer.next_token();
        let kind = token.kind;
        tokens.push(token);
        if kind == TokenKind::Eof {
            break;
        }
    }

    let mut parser = Parser::new(tokens, source.to_string());
    let root = parser.parse_source_file();

    let mut formatter = Formatter::new(source);
    formatter.format_node(&root);
    formatter.finish()
}

struct Formatter<'a> {
    source: &'a str,
    output: String,
    indent_level: usize,
    needs_indent: bool,
    last_token: Option<TokenKind>,
    last_was_generic_close: bool,
    last_was_generic_args_close: bool,
    in_array_expr: usize,
}

impl<'a> Formatter<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            output: String::new(),
            indent_level: 0,
            needs_indent: true,
            last_token: None,
            last_was_generic_close: false,
            last_was_generic_args_close: false,
            in_array_expr: 0,
        }
    }

    fn finish(self) -> String {
        let trimmed = self.output.trim_end();
        if trimmed.is_empty() {
            String::new()
        } else {
            format!("{}\n", trimmed)
        }
    }

    fn indent(&mut self) {
        self.indent_level += 1;
    }

    fn dedent(&mut self) {
        if self.indent_level > 0 {
            self.indent_level -= 1;
        }
    }

    fn push_str(&mut self, s: &str) {
        if self.needs_indent && !s.trim().is_empty() {
            self.output.push_str(&"    ".repeat(self.indent_level));
            self.needs_indent = false;
        }
        self.output.push_str(s);
        if s.ends_with('\n') {
            self.needs_indent = true;
        }
    }

    fn push_newline(&mut self) {
        while self.output.ends_with(' ') {
            self.output.pop();
        }
        if !self.output.ends_with('\n') {
            self.output.push('\n');
            self.needs_indent = true;
        }
    }

    fn push_blank_line(&mut self) {
        if !self.output.ends_with("\n\n") {
            if !self.output.ends_with('\n') {
                self.output.push('\n');
            }
            self.output.push('\n');
            self.needs_indent = true;
        }
    }

    fn push_space(&mut self) {
        if !self.output.ends_with(' ') && !self.output.ends_with('\n') {
            self.output.push(' ');
        }
    }

    fn format_node(&mut self, node: &SyntaxNode) {
        match node.kind {
            NodeKind::GenericParams | NodeKind::GenericArgs => {
                let is_args = node.kind == NodeKind::GenericArgs;
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(tok)
                            if matches!(
                                tok.kind,
                                TokenKind::Lt | TokenKind::Gt | TokenKind::Shr
                            ) =>
                        {
                            self.format_token_with_generic(tok, true);
                            if matches!(tok.kind, TokenKind::Gt | TokenKind::Shr) {
                                self.last_was_generic_args_close = is_args;
                            }
                        }
                        _ => self.format_element(child),
                    }
                }
            }
            NodeKind::SourceFile => {
                for (i, child) in node.children.iter().enumerate() {
                    self.format_element(child);
                    if let SyntaxElement::Node(_) = child {
                        if i < node.children.len() - 1 {
                            self.push_blank_line();
                        }
                    }
                }
            }
            NodeKind::Block
            | NodeKind::ShapeDecl
            | NodeKind::ScrollDecl
            | NodeKind::WeaveDecl
            | NodeKind::ImplBlock
            | NodeKind::BranchExpr
            | NodeKind::WardDecl
            | NodeKind::DualDecl
            | NodeKind::MacroDecl
            | NodeKind::StructLiteral => {
                for child in &node.children {
                    match child {
                        SyntaxElement::Token(t) if t.kind == TokenKind::OpenBrace => {
                            self.push_space();
                            self.format_token(t);
                            self.indent();
                            self.push_newline();
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::CloseBrace => {
                            self.dedent();
                            if !self.output.ends_with('\n') {
                                self.push_newline();
                            }
                            self.format_token(t);
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::Comma => {
                            self.format_token(t);
                            self.push_newline();
                        }
                        SyntaxElement::Token(t) if t.kind == TokenKind::Semicolon => {
                            self.format_token(t);
                            self.push_newline();
                        }
                        _ => {
                            self.format_element(child);

                            // For statements in a block, add newline if not already there
                            if node.kind == NodeKind::Block
                                && matches!(
                                    child,
                                    SyntaxElement::Node(n)
                                        if matches!(
                                            n.kind,
                                            NodeKind::LetStmt
                                                | NodeKind::ExprStmt
                                                | NodeKind::GivenExpr
                                                | NodeKind::WhileExpr
                                                | NodeKind::EachExpr
                                                | NodeKind::LoopExpr
                                                | NodeKind::BranchExpr
                                                | NodeKind::ZoneExpr
                                                | NodeKind::AssignStmt
                                                | NodeKind::GiveStmt
                                                | NodeKind::BreakExpr
                                                | NodeKind::NextExpr
                                                | NodeKind::SeekExpr
                                                | NodeKind::StaticDecl
                                                | NodeKind::EchoDecl
                                                | NodeKind::BridgeDecl
                                        )
                                )
                                && !self.output.ends_with('\n')
                            {
                                self.push_newline();
                            }
                        }
                    }
                }
            }
            NodeKind::Effect => {
                self.push_space();
                for child in &node.children {
                    self.format_element(child);
                }
            }
            NodeKind::Field
            | NodeKind::Variant
            | NodeKind::LetStmt
            | NodeKind::Param
            | NodeKind::GenericParam => {
                for child in &node.children {
                    self.format_element(child);
                }
            }
            NodeKind::ArrayExpr => {
                self.in_array_expr += 1;
                for child in &node.children {
                    self.format_element(child);
                }
                self.in_array_expr -= 1;
            }
            _ => {
                for child in &node.children {
                    self.format_element(child);
                }
            }
        }
    }

    fn format_element(&mut self, element: &SyntaxElement) {
        match element {
            SyntaxElement::Node(n) => self.format_node(n),
            SyntaxElement::Token(t) => {
                if t.kind == TokenKind::Whitespace {
                    return;
                }
                if t.kind == TokenKind::Comment {
                    let text = self
                        .source
                        .get(t.span.lo.0 as usize..t.span.hi.0 as usize)
                        .unwrap_or("");
                    self.push_str(text);
                    self.push_newline();
                    self.last_token = None;
                    self.last_was_generic_close = false;
                    self.last_was_generic_args_close = false;
                    return;
                }
                self.format_token(t);
            }
        }
    }

    fn format_token(&mut self, token: &izel_lexer::Token) {
        self.format_token_with_generic(token, false);
    }

    fn format_token_with_generic(&mut self, token: &izel_lexer::Token, is_generic_angle: bool) {
        let text = self
            .source
            .get(token.span.lo.0 as usize..token.span.hi.0 as usize)
            .unwrap_or("");

        // Exclude Eof
        if token.kind == TokenKind::Eof {
            return;
        }

        let is_keyword = matches!(
            token.kind,
            TokenKind::Shape
                | TokenKind::Forge
                | TokenKind::Scroll
                | TokenKind::Weave
                | TokenKind::Ward
                | TokenKind::Impl
                | TokenKind::Dual
                | TokenKind::Alias
                | TokenKind::Let
                | TokenKind::Open
                | TokenKind::Hidden
                | TokenKind::Given
                | TokenKind::Else
                | TokenKind::Loop
                | TokenKind::While
                | TokenKind::Each
                | TokenKind::In
                | TokenKind::Branch
                | TokenKind::Break
                | TokenKind::Next
                | TokenKind::Give
                | TokenKind::Pure
                | TokenKind::Draw
                | TokenKind::Zone
                | TokenKind::Type
                | TokenKind::For
                | TokenKind::As
                | TokenKind::Of
                | TokenKind::Is
                | TokenKind::Not
                | TokenKind::And
                | TokenKind::Or
                | TokenKind::Static
                | TokenKind::Extern
                | TokenKind::Comptime
                | TokenKind::Macro
                | TokenKind::Echo
                | TokenKind::Raw
                | TokenKind::Bridge
                | TokenKind::Flow
                | TokenKind::Tide
                | TokenKind::Seek
                | TokenKind::Catch
                | TokenKind::Pkg
                | TokenKind::Sole
                | TokenKind::Bind
                | TokenKind::True
                | TokenKind::False
                | TokenKind::Nil
        );

        let is_prefix_minus_or_star = matches!(
            token.kind,
            TokenKind::Minus | TokenKind::Star | TokenKind::Ampersand
        ) && !self.last_was_generic_args_close
            && !matches!(
                self.last_token,
                Some(
                    TokenKind::Ident
                        | TokenKind::Int { .. }
                        | TokenKind::Float
                        | TokenKind::Str { .. }
                        | TokenKind::InterpolatedStr { .. }
                        | TokenKind::Char { .. }
                        | TokenKind::Byte { .. }
                        | TokenKind::ByteStr { .. }
                        | TokenKind::True
                        | TokenKind::False
                        | TokenKind::Nil
                        | TokenKind::SelfKw
                        | TokenKind::SelfType
                        | TokenKind::CloseParen
                        | TokenKind::CloseBracket
                        | TokenKind::CloseBrace
                        | TokenKind::Question
                )
            );

        let space_before = !is_prefix_minus_or_star
            && !is_generic_angle
            && matches!(
                token.kind,
                TokenKind::Plus
                    | TokenKind::Minus
                    | TokenKind::Star
                    | TokenKind::Slash
                    | TokenKind::Percent
                    | TokenKind::Ampersand
                    | TokenKind::Bar
                    | TokenKind::Pipe
                    | TokenKind::Caret
                    | TokenKind::Shl
                    | TokenKind::Shr
                    | TokenKind::Equal
                    | TokenKind::PlusEqual
                    | TokenKind::MinusEqual
                    | TokenKind::StarEqual
                    | TokenKind::SlashEqual
                    | TokenKind::PercentEqual
                    | TokenKind::QuestionQuestion
                    | TokenKind::EqEq
                    | TokenKind::NotEq
                    | TokenKind::Lt
                    | TokenKind::Gt
                    | TokenKind::Le
                    | TokenKind::Ge
                    | TokenKind::Arrow
                    | TokenKind::FatArrow
                    | TokenKind::And
                    | TokenKind::Or
                    | TokenKind::Else
                    | TokenKind::For
                    | TokenKind::In
                    | TokenKind::As
                    | TokenKind::Of
                    | TokenKind::Is
                    | TokenKind::Catch
            );

        let is_value_keyword = matches!(
            token.kind,
            TokenKind::True
                | TokenKind::False
                | TokenKind::Nil
                | TokenKind::Break
                | TokenKind::Next
        );

        let space_after = space_before
            || (is_keyword && !is_value_keyword)
            || matches!(token.kind, TokenKind::Comma | TokenKind::Colon)
            || (token.kind == TokenKind::Semicolon && self.in_array_expr > 0);

        let space_after_generic_close = self.last_was_generic_close
            && (matches!(
                token.kind,
                TokenKind::Ident
                    | TokenKind::SelfKw
                    | TokenKind::SelfType
                    | TokenKind::Ampersand
                    | TokenKind::AmpersandTilde
                    | TokenKind::Star
            ) || is_keyword);

        if space_before || space_after_generic_close {
            self.push_space();
        }

        self.push_str(text);

        if space_after {
            self.push_space();
        }

        self.last_token = Some(token.kind);
        self.last_was_generic_close =
            is_generic_angle && matches!(token.kind, TokenKind::Gt | TokenKind::Shr);
        self.last_was_generic_args_close = false;
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::Formatter;
    use izel_lexer::{Token, TokenKind};
    use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
    use izel_span::{BytePos, SourceId, Span};

    fn token(kind: TokenKind, lo: u32, hi: u32) -> Token {
        Token::new(kind, Span::new(BytePos(lo), BytePos(hi), SourceId(0)))
    }

    #[test]
    fn formatter_helpers_update_newline_tracking() {
        let mut formatter = Formatter::new("line");

        formatter.push_str("line\n");
        assert!(formatter.needs_indent);

        formatter.push_str("next");
        formatter.push_blank_line();
        assert!(formatter.output.ends_with("\n\n"));
        assert!(formatter.needs_indent);

        let before = formatter.output.clone();
        formatter.push_blank_line();
        assert_eq!(formatter.output, before);
    }

    #[test]
    fn formatter_handles_comment_tokens_as_full_lines() {
        let mut formatter = Formatter::new("//x");
        formatter.format_element(&SyntaxElement::Token(token(TokenKind::Comment, 0, 3)));

        assert_eq!(formatter.output, "//x\n");
    }

    #[test]
    fn formatter_block_tokens_cover_comma_and_semicolon_paths() {
        let node = SyntaxNode::new(
            NodeKind::Block,
            vec![
                SyntaxElement::Token(token(TokenKind::OpenBrace, 0, 1)),
                SyntaxElement::Token(token(TokenKind::Comma, 1, 2)),
                SyntaxElement::Token(token(TokenKind::Semicolon, 2, 3)),
                SyntaxElement::Token(token(TokenKind::CloseBrace, 3, 4)),
            ],
        );
        let mut formatter = Formatter::new("{,;}");

        formatter.format_node(&node);

        let has_comma_space_newline = formatter.output.contains(", \n");
        let has_comma_newline = formatter.output.contains(",\n");
        assert!(has_comma_space_newline || has_comma_newline);
        assert!(formatter.output.contains(";\n"));
    }

    #[test]
    fn formatter_helpers_cover_space_newline_blankline_and_dedent_paths() {
        let mut formatter = Formatter::new("x");

        // push_space: one push when allowed, no duplicate spaces.
        formatter.push_str("x");
        formatter.push_space();
        formatter.push_space();
        assert!(formatter.output.ends_with("x "));

        // push_newline: no-op when already newline, then write once when needed.
        formatter.push_newline();
        let before = formatter.output.clone();
        formatter.push_newline();
        assert_eq!(formatter.output, before);

        // push_blank_line: add exactly one blank line and then keep stable.
        formatter.push_blank_line();
        let blank_once = formatter.output.clone();
        formatter.push_blank_line();
        assert_eq!(formatter.output, blank_once);

        // dedent branch where indent level is > 0.
        formatter.dedent();
        formatter.indent();
        formatter.dedent();
        assert_eq!(formatter.indent_level, 0);
    }

    #[test]
    fn formatter_ignores_eof_token() {
        let mut formatter = Formatter::new("");
        formatter.format_token(&token(TokenKind::Eof, 0, 0));

        assert!(formatter.output.is_empty());
    }

    #[test]
    fn formatter_covers_whitespace_indent_push_space_and_control_flow_in_block() {
        let mut f = Formatter::new("");
        f.indent();
        // needs_indent == true && s.trim().is_empty() == true (L61 false branch)
        f.push_str("   ");
        // output ends with newline so push_space is a no-op (L92 false branch)
        f.push_newline();
        let after_nl = f.output.clone();
        f.push_space();
        assert_eq!(f.output, after_nl);

        // Block containing GivenExpr, WhileExpr, LoopExpr (L144-146)
        let src = r#"forge demo(x: i64) -> i64 {
given x > 0 { give 1 }
while x > 1 { break }
loop { break }
give 0
}"#;
        let out = crate::format_source(src);
        assert!(out.contains("given"));
        assert!(out.contains("while"));
        assert!(out.contains("loop"));

        // Wave 5C: cover SourceFile multi-items + trivia (L102-104), Effect (L155-157),
        // Field/Variant/LetStmt/Param/GenericParam (L165-166), and Block vs non-Block (L141-146)
        let src2 = r#"// leading comment
shape Pair<T> { a: T, b: i64 }
choice Opt { Some(i64), None }
forge first(x: i64) -> i64 !io {
    let y = x;
    y + 1;
    given y > 0 { give y; }
    while y > 1 { break; }
    loop { break; }
    give 0
}
forge second() -> i64 { 2 }
"#;
        let out2 = crate::format_source(src2);
        assert!(out2.contains("forge first"));
        assert!(out2.contains("forge second"));
        assert!(out2.contains("!io"));
    }

    #[test]
    fn wave6_formatter_control_flow_stmt_newlines() {
        let src = "forge f(x: i64) -> i64 { given x > 0 { 1 } else { 2 } while x > 0 { break; } loop { break; } 0 }";
        let out = crate::format_source(src);
        assert!(out.contains("given"));
        assert!(out.contains("while"));
        assert!(out.contains("loop"));
    }

    #[test]
    fn wave7_formatter_direct_control_flow_and_trailing_nl() {
        use izel_lexer::{Token, TokenKind};
        use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
        use izel_span::{BytePos, SourceId, Span};

        let src = "{given x {} while x {} loop {} let a = 1;\n}";
        let mk_tok = |kind: TokenKind, start: usize, end: usize| {
            SyntaxElement::Token(Token::new(
                kind,
                Span::new(BytePos(start as u32), BytePos(end as u32), SourceId(0)),
            ))
        };
        let block = SyntaxNode {
            kind: NodeKind::Block,
            children: vec![
                mk_tok(TokenKind::OpenBrace, 0, 1),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::GivenExpr,
                    children: vec![mk_tok(TokenKind::Given, 1, 6)],
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::WhileExpr,
                    children: vec![mk_tok(TokenKind::While, 12, 17)],
                }),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::LoopExpr,
                    children: vec![mk_tok(TokenKind::Loop, 23, 27)],
                }),
                // LetStmt containing a Block-like child or semicolon so output ends with '\n'
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::LetStmt,
                    children: vec![SyntaxElement::Node(SyntaxNode {
                        kind: NodeKind::Block,
                        children: vec![
                            mk_tok(TokenKind::OpenBrace, 0, 1),
                            mk_tok(TokenKind::Semicolon, 40, 41),
                        ],
                    })],
                }),
                mk_tok(TokenKind::CloseBrace, 42, 43),
            ],
        };
        let mut f = Formatter::new(src);
        f.format_node(&block);
        let out = f.output;
        assert!(out.contains("given"));
        assert!(out.contains("while"));
        assert!(out.contains("loop"));
    }

    #[test]
    fn test_v0590_prefix_minus_star_and_binary_ops_spacing() {
        let out = crate::format_source("forge f(p: *i32) -> i32 { let a = -1\n let b = *p\n let c = a%b&1|2^3<<1>>1\n each x in items { a }\n branch a { _ => b }\n zone z { a }\n give a - b * 2\n }");
        assert!(out.contains("*i32"), "got: {out}");
        assert!(out.contains("-1"), "got: {out}");
        assert!(out.contains("*p"), "got: {out}");
        assert!(out.contains("a % b"), "got: {out}");
        assert!(out.contains("a - b * 2"), "got: {out}");
    }

    #[test]
    fn test_v0600_bang_prefix_minus_compact() {
        let formatted = crate::format_source("forge main() -> bool { give !-x; }");
        assert!(
            formatted.contains("!-x"),
            "expected compact !-x, got: {}",
            formatted
        );
    }

    #[test]
    fn test_v0670_formatter_spaces_compound_assign_and_null_coalesce() {
        let src = "forge f() { a+=1\n a-=2\n let x = a??b }";
        let formatted = crate::format_source(src);
        assert!(formatted.contains("a += 1"), "got:\n{formatted}");
        assert!(formatted.contains("a -= 2"), "got:\n{formatted}");
        assert!(formatted.contains("a ?? b"), "got:\n{formatted}");
    }

    #[test]
    fn test_v0680_formatter_bar_compound_assign_and_prefix_ampersand() {
        let src = "forge f(x: &i32) -> i32 { let ~a = 1|2; a*=3; a/=2; a%=5; let r = &a; give a }";
        let formatted = crate::format_source(src);
        assert!(formatted.contains("x: &i32"), "got: {}", formatted);
        assert!(formatted.contains("1 | 2"), "got: {}", formatted);
        assert!(formatted.contains("a *= 3"), "got: {}", formatted);
        assert!(formatted.contains("a /= 2"), "got: {}", formatted);
        assert!(formatted.contains("a %= 5"), "got: {}", formatted);
        assert!(formatted.contains("let r = &a"), "got: {}", formatted);
    }

    #[test]
    fn test_v0690_formatter_generic_angles_no_spaces() {
        let formatted = super::format_source("forge id<T>(x: Vec<T>) -> T { give x }");
        assert!(
            formatted.contains("id<T>") && formatted.contains("Vec<T>"),
            "unexpected generic formatting: {}",
            formatted
        );
    }

    #[test]
    fn test_v0710_generic_close_spacing_and_nested_shr() {
        // Synthesize `impl<T> Foo` and `Vec<Vec<i32>>` CSTs
        let src = "impl<T>Foo Vec<Vec<i32>>";
        let gp = SyntaxNode::new(
            NodeKind::GenericParams,
            vec![
                SyntaxElement::Token(token(TokenKind::Lt, 4, 5)),
                SyntaxElement::Token(token(TokenKind::Ident, 5, 6)),
                SyntaxElement::Token(token(TokenKind::Gt, 6, 7)),
            ],
        );
        let ga = SyntaxNode::new(
            NodeKind::GenericArgs,
            vec![
                SyntaxElement::Token(token(TokenKind::Lt, 14, 15)),
                SyntaxElement::Token(token(TokenKind::Ident, 15, 18)),
                SyntaxElement::Token(token(TokenKind::Lt, 18, 19)),
                SyntaxElement::Token(token(TokenKind::Ident, 19, 22)),
                SyntaxElement::Token(token(TokenKind::Shr, 22, 24)),
            ],
        );
        let mut f = Formatter::new(src);
        f.format_token(&token(TokenKind::Ident, 0, 4));
        f.format_node(&gp);
        f.format_token(&token(TokenKind::Ident, 7, 10));
        assert_eq!(f.output, "impl<T> Foo");

        let mut f2 = Formatter::new(src);
        f2.format_token(&token(TokenKind::Ident, 11, 14));
        f2.format_node(&ga);
        assert_eq!(f2.output, "Vec<Vec<i32>>");
    }

    #[test]
    fn test_v0720_generic_close_space_before_self_and_prefix_ops() {
        let src = "impl<T>Self self &*";
        let gp = SyntaxNode::new(
            NodeKind::GenericParams,
            vec![
                SyntaxElement::Token(token(TokenKind::Lt, 4, 5)),
                SyntaxElement::Token(token(TokenKind::Ident, 5, 6)),
                SyntaxElement::Token(token(TokenKind::Gt, 6, 7)),
            ],
        );
        for (tok, expected) in [
            (token(TokenKind::SelfType, 7, 11), "impl<T> Self"),
            (token(TokenKind::SelfKw, 12, 16), "impl<T> self"),
            (token(TokenKind::Ampersand, 17, 18), "impl<T> &"),
            (token(TokenKind::Star, 18, 19), "impl<T> *"),
        ] {
            let mut f = Formatter::new(src);
            f.format_token(&token(TokenKind::Ident, 0, 4));
            f.format_node(&gp);
            f.format_token(&tok);
            assert_eq!(f.output, expected);
        }
    }

    #[test]
    fn v0730_generic_close_space_before_open_bracket_and_not_after_gt_op() {
        let src = "impl<T>[x]";
        let gp = SyntaxNode::new(
            NodeKind::GenericParams,
            vec![
                SyntaxElement::Token(token(TokenKind::Lt, 4, 5)),
                SyntaxElement::Token(token(TokenKind::Ident, 5, 6)),
                SyntaxElement::Token(token(TokenKind::Gt, 6, 7)),
            ],
        );
        let mut f = Formatter::new(src);
        f.format_token(&token(TokenKind::Ident, 0, 4));
        f.format_node(&gp);
        f.format_token(&token(TokenKind::OpenBracket, 7, 8));
        assert_eq!(f.output, "impl<T>[");

        // Comment after generic close resets last_was_generic_close
        let cmt_src = "impl<T>// c\nx";
        let mut fc = Formatter::new(cmt_src);
        fc.format_token(&token(TokenKind::Ident, 0, 4));
        fc.format_node(&gp);
        fc.format_element(&SyntaxElement::Token(token(TokenKind::Comment, 7, 11)));
        assert!(!fc.last_was_generic_close);
        assert!(fc.last_token.is_none());

        // Non-generic `>` comparison operator must not set last_was_generic_close
        let cmp_src = "a>b";
        let mut f2 = Formatter::new(cmp_src);
        f2.format_token(&token(TokenKind::Ident, 0, 1));
        f2.format_token(&token(TokenKind::Gt, 1, 2));
        assert!(!f2.last_was_generic_close);
        f2.format_token(&token(TokenKind::Ident, 2, 3));
        assert_eq!(f2.output, "a > b");
    }
    #[test]
    fn test_v0990_formatter_generic_close_minus_and_array_repeat_semicolon() {
        let src = "forge main() { let b = [0; 10]; }";
        let out = crate::format_source(src);
        assert!(out.contains("[0; 10]"), "got: {out}");
        assert_eq!(
            out,
            crate::format_source(&out),
            "formatter must be idempotent"
        );

        // Direct CST test: GenericArgs closing `>` followed by binary `-`
        let node = SyntaxNode::new(
            NodeKind::BinaryExpr,
            vec![
                SyntaxElement::Node(SyntaxNode::new(
                    NodeKind::GenericArgs,
                    vec![
                        SyntaxElement::Token(token(TokenKind::Lt, 0, 1)),
                        SyntaxElement::Token(token(TokenKind::Ident, 1, 2)),
                        SyntaxElement::Token(token(TokenKind::Gt, 2, 3)),
                    ],
                )),
                SyntaxElement::Token(token(TokenKind::Minus, 4, 5)),
                SyntaxElement::Token(token(
                    TokenKind::Int {
                        base: izel_lexer::Base::Decimal,
                        empty_int: false,
                    },
                    6,
                    7,
                )),
            ],
        );
        let mut f = Formatter::new("<T> - 1");
        f.format_node(&node);
        assert_eq!(f.output, "<T> - 1");
    }

    #[test]
    fn test_v01000_generic_args_binary_star_and_amp_spacing() {
        for (src, op_kind) in [("<T>*2", TokenKind::Star), ("<T>&x", TokenKind::Ampersand)] {
            let ga = SyntaxNode::new(
                NodeKind::GenericArgs,
                vec![
                    SyntaxElement::Token(token(TokenKind::Lt, 0, 1)),
                    SyntaxElement::Token(token(TokenKind::Ident, 1, 2)),
                    SyntaxElement::Token(token(TokenKind::Gt, 2, 3)),
                ],
            );
            let rhs = if op_kind == TokenKind::Star {
                token(
                    TokenKind::Int {
                        base: izel_lexer::Base::Decimal,
                        empty_int: false,
                    },
                    4,
                    5,
                )
            } else {
                token(TokenKind::Ident, 4, 5)
            };
            let mut f = Formatter::new(src);
            f.format_node(&ga);
            f.format_token(&token(op_kind, 3, 4));
            f.format_token(&rhs);
            let expected = if op_kind == TokenKind::Star {
                "<T> * 2"
            } else {
                "<T> & x"
            };
            assert_eq!(f.output, expected);
        }
    }

    #[test]
    fn test_v01080_formatter_handles_bind_ampersand_tilde_and_blocks() {
        let src = "forge f(x: &~i32) -> i32 { let r = &~x give 0 }";
        let formatted = crate::format_source(src);
        assert!(formatted.contains("x: &~i32"), "got: {formatted}");
        assert!(formatted.contains("let r = &~x"), "got: {formatted}");
        assert!(formatted.contains("give 0"), "got: {formatted}");
        let bind_src = "forge g() { bind x = 1 }";
        let bind_fmt = crate::format_source(bind_src);
        assert!(bind_fmt.contains("bind x"), "got: {bind_fmt}");
    }
}
