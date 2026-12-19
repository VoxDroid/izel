use izel_lexer::{Lexer, TokenKind};
use izel_parser::Parser;
use izel_resolve::Resolver;

fn lex_all(src: &str) -> Vec<izel_lexer::Token> {
    let mut lexer = Lexer::new(src, izel_span::SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let is_eof = tok.kind == TokenKind::Eof;
        tokens.push(tok);
        if is_eof {
            break;
        }
    }
    tokens
}

#[test]
fn wave7_rlib_resolve_coverage() {
    let cases = [
        "shape Foo { x: i64 }\nimpl Foo { forge bar(self) -> i64 { give 1 } }\nward W { forge m() -> i64 }\nforge main() -> i64 { let ~a = 1; let b = a; give b }",
        "choice Opt { Some(i64), None }\nforge f(x: i64) -> i64 { given x > 0 { give 1 } else { give 2 } }",
        "forge u() -> i64 { give unknown_sym }",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let root = p.parse_source_file();
        let mut r = Resolver::new(None);
        r.resolve_source_file(&root, src);
    }
}

#[test]
fn wave8_rlib_resolve_closure() {
    use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
    use izel_span::{BytePos, SourceId, Span};

    let tmp = std::env::temp_dir().join(format!("izel_resolve_w8_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Circular module load (L167-168)
    std::fs::write(tmp.join("a.iz"), "draw b\nforge fa() -> i64 { give 1 }\n").unwrap();
    std::fs::write(tmp.join("b.iz"), "draw a\nforge fb() -> i64 { give 2 }\n").unwrap();
    // 2. Unreadable/non-UTF8 module file (L175-176)
    std::fs::write(tmp.join("bad.iz"), [0xffu8, 0xfe, 0xfd]).unwrap();

    let src = "draw a\ndraw bad\nshape Foo { x: i64 }\nward 123 {}\n";
    let mut p = Parser::new(lex_all(src), src.to_string());
    let root = p.parse_source_file();
    let mut r = Resolver::new(Some(tmp.clone()));
    r.resolve_source_file(&root, src);

    // 3. Synthetic CST nodes for remaining branches:
    // - ImplBlock with direct Token(Ident) resolving to Foo (L270-271)
    // - LetStmt with NodeKind::Ident, NodeKind::Identifier, NodeKind::Pattern, and no binding (L447/455-457/488)
    // - Param with two Ident tokens (L556 F)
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
    let impl_node = SyntaxNode::new(NodeKind::ImplBlock, vec![tok(TokenKind::Ident, 0, 3)]);
    let let_ident = SyntaxNode::new(
        NodeKind::LetStmt,
        vec![
            tok(TokenKind::Let, 0, 0),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Ident,
                vec![tok(TokenKind::Ident, 4, 5)],
            )),
        ],
    );
    let let_identifier = SyntaxNode::new(
        NodeKind::LetStmt,
        vec![
            tok(TokenKind::Let, 0, 0),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Identifier,
                vec![tok(TokenKind::Ident, 4, 5)],
            )),
        ],
    );
    let let_pattern = SyntaxNode::new(
        NodeKind::LetStmt,
        vec![
            tok(TokenKind::Let, 0, 0),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::Pattern,
                vec![tok(TokenKind::Ident, 6, 7)],
            )),
        ],
    );
    let let_empty = SyntaxNode::new(NodeKind::LetStmt, vec![tok(TokenKind::Let, 0, 0)]);
    let param_two = SyntaxNode::new(
        NodeKind::Param,
        vec![tok(TokenKind::Ident, 4, 5), tok(TokenKind::Ident, 6, 7)],
    );
    let syn_root = SyntaxNode::new(
        NodeKind::SourceFile,
        vec![
            SyntaxElement::Node(impl_node),
            SyntaxElement::Node(let_ident),
            SyntaxElement::Node(let_identifier),
            SyntaxElement::Node(let_pattern),
            SyntaxElement::Node(let_empty),
            SyntaxElement::Node(param_two),
        ],
    );
    r.resolve_source_file(&syn_root, syn_src);
    let _ = std::fs::remove_dir_all(&tmp);
}
