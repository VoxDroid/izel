use izel_lexer::{Lexer, TokenKind};
use izel_span::SourceId;

#[test]
fn wave6_lexer_rlib_branch_closure() {
    // 1. Raw string `r"hello"` (hits `r` + `"` without `#`, L222 T)
    // 2. Raw string `r#"hi"##` (hits closing_hashes == hashes, L432 F)
    // 3. Unterminated byte string `b"abc` (hits while bump() == None, L375 F)
    // 4. Cursor EOF peek/bump (hits cursor.rs remaining branch)
    for src in [
        r#"r"hello""#,
        r###"r#"hi"##"###,
        "b\"unterminated",
        "r#\"unterminated\"#",
        "",
    ] {
        let mut lex = Lexer::new(src, SourceId(0));
        loop {
            let tok = lex.next_token();
            if tok.kind == TokenKind::Eof {
                break;
            }
        }
    }
}
