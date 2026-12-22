use izel_lexer::{Token, TokenKind};
use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
use izel_resolve::Resolver;
use izel_span::{BytePos, SourceId, Span};

#[test]
fn wave10_resolve_rlib_edge_branches() {
    let src = "open ward W {} let 1 = 2; forge f() {}";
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
    let let1 = SyntaxNode::new(
        NodeKind::LetStmt,
        vec![
            tok(TokenKind::Ident, 0, 4),
            tok(TokenKind::Let, 15, 18),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Literal,
                vec![tok(TokenKind::True, 19, 20)],
            )),
        ],
    );
    let ward1 = SyntaxNode::new(
        NodeKind::WardDecl,
        vec![
            tok(TokenKind::Open, 0, 4),
            tok(TokenKind::Ward, 5, 9),
            tok(TokenKind::Ident, 10, 11),
        ],
    );
    let root = SyntaxNode::new(
        NodeKind::SourceFile,
        vec![SyntaxElement::Node(let1), SyntaxElement::Node(ward1)],
    );
    let mut resolver = Resolver::new(None);
    resolver.resolve_source_file(&root, src);
}

#[test]
fn struct_pattern_field_label_colon_in_rlib() {
    use izel_lexer::{Token, TokenKind};
    use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
    use izel_resolve::Resolver;
    use izel_span::{BytePos, SourceId, Span};

    let tok = |kind, start, end| {
        SyntaxElement::Token(Token {
            kind,
            span: Span::new(BytePos(start), BytePos(end), SourceId(0)),
        })
    };
    let src = "let Point { x : a, y } = p;";
    let root = SyntaxNode {
        kind: NodeKind::SourceFile,
        children: vec![SyntaxElement::Node(SyntaxNode {
            kind: NodeKind::LetStmt,
            children: vec![
                tok(TokenKind::Let, 0, 3),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Pattern,
                    children: vec![
                        tok(TokenKind::Ident, 4, 9),
                        tok(TokenKind::OpenBrace, 10, 11),
                        tok(TokenKind::Ident, 12, 13),
                        tok(TokenKind::Whitespace, 13, 14),
                        tok(TokenKind::Colon, 14, 15),
                        tok(TokenKind::Ident, 16, 17),
                        tok(TokenKind::Comma, 17, 18),
                        tok(TokenKind::Ident, 19, 20),
                        tok(TokenKind::CloseBrace, 21, 22),
                    ],
                }),
            ],
        })],
    };
    let mut r = Resolver::new(None);
    r.resolve_source_file(&root, src);
}

#[test]
fn test_v0570_struct_pattern_qualified_unit_variant_rlib() {
    let tok = |kind: TokenKind, start: u32, end: u32| {
        SyntaxElement::Token(Token {
            kind,
            span: Span::new(BytePos(start), BytePos(end), SourceId(0)),
        })
    };
    let src = "let Outer { f: Mod::Val, x } = o;";
    let root = SyntaxNode {
        kind: NodeKind::SourceFile,
        children: vec![SyntaxElement::Node(SyntaxNode {
            kind: NodeKind::LetStmt,
            children: vec![
                tok(TokenKind::Let, 0, 3),
                SyntaxElement::Node(SyntaxNode {
                    kind: NodeKind::Pattern,
                    children: vec![
                        tok(TokenKind::Ident, 4, 9),
                        tok(TokenKind::OpenBrace, 10, 11),
                        tok(TokenKind::Ident, 12, 13),
                        tok(TokenKind::Colon, 13, 14),
                        tok(TokenKind::Ident, 15, 18),
                        tok(TokenKind::DoubleColon, 18, 20),
                        tok(TokenKind::Ident, 20, 23),
                        tok(TokenKind::Comma, 23, 24),
                        tok(TokenKind::Ident, 25, 26),
                        tok(TokenKind::CloseBrace, 27, 28),
                    ],
                }),
            ],
        })],
    };
    let mut r = Resolver::new(None);
    r.resolve_source_file(&root, src);
    assert!(r.current_scope.resolve("x").is_some());
    assert!(r.current_scope.resolve("Val").is_none());
}
