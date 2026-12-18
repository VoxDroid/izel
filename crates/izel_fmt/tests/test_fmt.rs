use izel_fmt::format_source;

#[test]
fn format_source_is_idempotent() {
    let source = "forge main(){let x=1+2;give x}";

    let once = format_source(source);
    let twice = format_source(&once);

    assert_eq!(once, twice);
}

#[test]
fn format_source_normalizes_operator_spacing_and_newline() {
    let source = "forge main(){give 1+2}";
    let formatted = format_source(source);

    assert!(formatted.contains("1 + 2"));
    assert!(formatted.ends_with('\n'));
}

#[test]
fn format_source_preserves_ast_semantics() {
    use izel_ast_lower::Lowerer;
    use izel_lexer::{Lexer, TokenKind};
    use izel_parser::ast::{AlphaEq, Item};
    use izel_parser::Parser;
    use izel_span::SourceId;

    fn parse_and_lower(src: &str) -> izel_parser::ast::Module {
        let mut lexer = Lexer::new(src, SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let kind = tok.kind;
            tokens.push(tok);
            if kind == TokenKind::Eof {
                break;
            }
        }
        let mut parser = Parser::new(tokens, src.to_string());
        let root = parser.parse_source_file();
        Lowerer::new(src).lower_module(&root)
    }

    let source =
        "forge compute(a:i32,b:i32)->i32{let sum=a+b;given sum>10{give sum*2}else{give sum+1}}";
    let formatted = format_source(source);

    let before = parse_and_lower(source);
    let after = parse_and_lower(&formatted);

    assert_eq!(before.items.len(), after.items.len());
    match (&before.items[0], &after.items[0]) {
        (Item::Forge(f1), Item::Forge(f2)) => {
            assert_eq!(f1.name, f2.name);
            assert_eq!(f1.params.len(), f2.params.len());
            let b1 = f1.body.as_ref().expect("before forge body");
            let b2 = f2.body.as_ref().expect("after forge body");
            assert!(b1.alpha_eq(b2), "formatted AST should be alpha-equivalent");
        }
        _ => panic!("expected Forge items before and after formatting"),
    }
}

#[test]
fn format_source_is_idempotent_across_complex_constructs() {
    let cases = [
        "draw std/math;\nforge main() -> i32 { let x: i32 = 1 + 2; give x; }\n",
        "shape Point { x: i32, y: i32 }\nforge sum(p: Point) -> i32 { give p.x + p.y; }\n",
        "forge io_demo() -> i32 !io { given true { give 1; } else { give 0; } }\n",
    ];
    for src in cases {
        let once = format_source(src);
        let twice = format_source(&once);
        assert_eq!(once, twice, "formatter not idempotent for: {src}");
    }
}
