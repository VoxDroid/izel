use izel_ast_lower::Lowerer;
use izel_lexer::{Lexer, TokenKind};
use izel_parser::Parser;

fn lex_all(src: &str) -> Vec<izel_lexer::Token> {
    let mut lexer = Lexer::new(src, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lexer.next_token();
        let eof = t.kind == TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    toks
}

#[test]
fn wave7_rlib_ast_lower_coverage() {
    let cases = [
        "const K: i64 = 10\nshape Pt<T> { x: T, y: T }\nchoice Opt<T> { Some(T), None }\nward Show { forge show(self) -> str }",
        "forge f(x: i64 = 1) -> i64 !io { let ~a = x; a = a + 1; given a > 0 { give a } else { give 0 } }",
        "forge g(xs: [i64]) -> i64 { zone z { raw { let v = 1; } } match xs { [h, ..t] => h, _ => 0 } }",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let root = p.parse_source_file();
        let m = Lowerer::new(src).lower_module(&root);
        assert!(!m.items.is_empty());
    }
}

#[test]
fn wave8_rlib_ast_lower_closure() {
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
}
