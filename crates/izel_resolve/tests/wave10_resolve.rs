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
