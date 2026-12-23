//! Lexical analyzer for the Izel programming language.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use izel_span::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TokenKind {
    // Keywords
    Forge,
    Shape,
    Scroll,
    Weave,
    Ward,
    Macro,
    Echo,
    Branch,
    Given,
    Else,
    Loop,
    Each,
    While,
    Break,
    Next,
    Give,
    Let,
    Raw,
    Bridge,
    Flow,
    Tide,
    Zone,
    Dual,
    Seek,
    Catch,
    Draw,
    Open,
    Hidden,
    Pkg,
    Pure,
    Sole,
    SelfKw,
    SelfType,
    True,
    False,
    Nil,
    As,
    In,
    Of,
    Is,
    Not,
    And,
    Or,
    Comptime,
    Static,
    Extern,
    Type,
    Alias,
    Impl,
    For,
    Bind,

    // Identifiers
    Ident,

    // Literals
    Int { base: Base, empty_int: bool },
    Float,
    Str { terminated: bool },
    InterpolatedStr { terminated: bool },
    ByteStr { terminated: bool },
    Char { terminated: bool },
    Byte { terminated: bool },

    // Sigils/Punctuation
    Tilde,            // ~
    Bang,             // !
    At,               // @
    Pipe,             // |>
    Bar,              // |
    DoubleColon,      // ::
    Arrow,            // ->
    FatArrow,         // =>
    DotDot,           // ..
    DotDotEq,         // ..=
    Dot,              // .
    Question,         // ?
    QuestionQuestion, // ??
    Pound,            // #
    Equal,            // =
    Plus,             // +
    Minus,            // -
    Star,             // *
    Slash,            // /
    Percent,          // %
    PlusEqual,        // +=
    MinusEqual,       // -=
    StarEqual,        // *=
    SlashEqual,       // /=
    PercentEqual,     // %=
    Caret,            // ^
    Ampersand,        // &
    AmpersandTilde,   // &~
    Lt,               // <
    Gt,               // >
    Shl,              // <<
    Shr,              // >>
    Le,               // <=
    Ge,               // >=
    EqEq,             // ==
    NotEq,            // !=
    OrOr,             // or (already keyword)
    AndAnd,           // and (already keyword)

    // Delimiters
    OpenParen,    // (
    CloseParen,   // )
    OpenBrace,    // {
    CloseBrace,   // }
    OpenBracket,  // [
    CloseBracket, // ]
    Comma,        // ,
    Semicolon,    // ;
    Colon,        // :

    // Special
    Whitespace,
    Comment,
    Unknown,
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Base {
    Binary,
    Octal,
    Decimal,
    Hexadecimal,
}

impl TokenKind {
    /// Returns true if this token may appear as a binding, field, or path identifier.
    pub fn is_naming_ident(self) -> bool {
        matches!(
            self,
            TokenKind::Ident
                | TokenKind::Next
                | TokenKind::Loop
                | TokenKind::Each
                | TokenKind::While
                | TokenKind::Break
                | TokenKind::Give
                | TokenKind::Type
                | TokenKind::Forge
                | TokenKind::Sole
                | TokenKind::Pure
                | TokenKind::Open
                | TokenKind::Hidden
                | TokenKind::Draw
                | TokenKind::Seek
                | TokenKind::Catch
                | TokenKind::Flow
                | TokenKind::Tide
                | TokenKind::Zone
                | TokenKind::Bridge
                | TokenKind::Raw
                | TokenKind::Echo
                | TokenKind::Ward
                | TokenKind::Scroll
                | TokenKind::Dual
                | TokenKind::Alias
                | TokenKind::Pkg
                | TokenKind::Comptime
                | TokenKind::Static
                | TokenKind::Extern
                | TokenKind::Bind
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}

pub mod cursor;
pub mod lexer;
pub mod string_reader;

pub use lexer::Lexer;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_span::SourceId;

    fn lex(source: &str) -> Vec<TokenKind> {
        let mut lexer = Lexer::new(source, SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let token = lexer.next_token();
            if token.kind == TokenKind::Eof {
                break;
            }
            if token.kind != TokenKind::Whitespace {
                tokens.push(token.kind);
            }
        }
        tokens
    }

    #[test]
    fn test_strings() {
        assert_eq!(
            lex(" \"hello\" "),
            vec![TokenKind::Str { terminated: true }]
        );
        assert_eq!(
            lex("\"hello\\nworld\""),
            vec![TokenKind::Str { terminated: true }]
        );
        assert_eq!(
            lex("\"\\u{1F600}\""),
            vec![TokenKind::Str { terminated: true }]
        );
        assert_eq!(
            lex("\"unterminated"),
            vec![TokenKind::Str { terminated: false }]
        );
    }

    #[test]
    fn test_compound_assign_tokens() {
        assert_eq!(
            lex("+= -= *= /= %="),
            vec![
                TokenKind::PlusEqual,
                TokenKind::MinusEqual,
                TokenKind::StarEqual,
                TokenKind::SlashEqual,
                TokenKind::PercentEqual,
            ]
        );
    }

    #[test]
    fn test_chars() {
        assert_eq!(lex("'a'"), vec![TokenKind::Char { terminated: true }]);
        assert_eq!(lex("'\\n'"), vec![TokenKind::Char { terminated: true }]);
        assert_eq!(
            lex("'\\u{1F600}'"),
            vec![TokenKind::Char { terminated: true }]
        );
    }

    #[test]
    fn test_empty_int_prefixes_set_empty_int_true() {
        for (src, expected_base) in [
            ("0x", Base::Hexadecimal),
            ("0b", Base::Binary),
            ("0o", Base::Octal),
        ] {
            let tok = crate::lexer::Lexer::new(src, izel_span::SourceId(0)).next_token();
            assert_eq!(
                tok.kind,
                TokenKind::Int {
                    base: expected_base,
                    empty_int: true
                },
                "failed for {src}"
            );
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v029_coverage_tests {
    use super::*;

    fn lex_all(src: &str) -> Vec<Token> {
        let mut l = Lexer::new(src, izel_span::SourceId(0));
        let mut out = Vec::new();
        loop {
            let t = l.next_token();
            let is_eof = t.kind == TokenKind::Eof;
            out.push(t);
            if is_eof {
                break;
            }
        }
        out
    }

    #[test]
    fn test_lex_all_keywords_sigils_operators_and_literals() {
        let src = r##"
forge shape scroll weave ward macro echo branch given else loop each while break next give
let raw bridge flow tide zone dual seek catch draw open hidden pkg pure sole self Self
true false nil as in of is not and or comptime static extern type alias impl for bind
~ &~ ?? ! != @ |> || | :: : -> -= - => == = ..= .. . += + *= * /= / %= % <= << < >= >> > && & ^ ? ; , ( ) [ ] { }
0x1F 0b1010 0o77 123_456 3.14 'a' '\n' b'x' b"rawbytes" r#"rawstr"# "hello\n\t\"\\" `hi {name}`
// line comment
/~ block /~ nested ~/ comment ~/
"##;
        let tokens = lex_all(src);
        let unknowns: Vec<_> = tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Unknown)
            .collect();
        assert!(
            unknowns.is_empty(),
            "unexpected TokenKind::Unknown: {:?}",
            unknowns
        );
        for expected in [
            TokenKind::Forge,
            TokenKind::Bind,
            TokenKind::Pipe,
            TokenKind::DotDotEq,
            TokenKind::FatArrow,
            TokenKind::NotEq,
            TokenKind::Tilde,
            TokenKind::AmpersandTilde,
            TokenKind::QuestionQuestion,
            TokenKind::Int {
                base: Base::Hexadecimal,
                empty_int: false,
            },
            TokenKind::Int {
                base: Base::Binary,
                empty_int: false,
            },
            TokenKind::Int {
                base: Base::Octal,
                empty_int: false,
            },
            TokenKind::Int {
                base: Base::Decimal,
                empty_int: false,
            },
            TokenKind::Float,
            TokenKind::Char { terminated: true },
            TokenKind::Byte { terminated: true },
            TokenKind::ByteStr { terminated: true },
            TokenKind::Str { terminated: true },
            TokenKind::InterpolatedStr { terminated: true },
            TokenKind::Comment,
        ] {
            assert!(
                tokens.iter().any(|t| t.kind == expected),
                "missing expected token kind {:?}",
                expected
            );
        }
    }

    #[test]
    fn test_lex_edge_cases_unterminated_and_unknown() {
        assert!(lex_all("\"unterminated")
            .iter()
            .any(|t| t.kind == TokenKind::Str { terminated: false }));
        assert!(lex_all("'u")
            .iter()
            .any(|t| t.kind == TokenKind::Char { terminated: false }));
        assert!(lex_all("b\"unterminated")
            .iter()
            .any(|t| t.kind == TokenKind::ByteStr { terminated: false }));
        assert!(lex_all("b'z")
            .iter()
            .any(|t| t.kind == TokenKind::Byte { terminated: false }));
        assert!(lex_all("0x").iter().any(|t| t.kind
            == TokenKind::Int {
                base: Base::Hexadecimal,
                empty_int: true,
            }));
        assert!(lex_all("0b").iter().any(|t| t.kind
            == TokenKind::Int {
                base: Base::Binary,
                empty_int: true,
            }));
        assert!(lex_all("0o").iter().any(|t| t.kind
            == TokenKind::Int {
                base: Base::Octal,
                empty_int: true,
            }));
        assert!(lex_all("$").iter().any(|t| t.kind == TokenKind::Unknown));
        assert!(lex_all("\\").iter().any(|t| t.kind == TokenKind::Unknown));
        assert!(lex_all("/~ unterminated block")
            .iter()
            .any(|t| t.kind == TokenKind::Comment));
        assert!(lex_all(r#"r"plain raw""#)
            .iter()
            .any(|t| t.kind == TokenKind::Str { terminated: true }));
        assert!(lex_all(r###"r#"hi"##"###)
            .iter()
            .any(|t| t.kind == TokenKind::Str { terminated: true }));
    }

    #[test]
    fn test_v0570_empty_char_and_byte_literals_do_not_consume_following_tokens() {
        let mut lex = Lexer::new("'' b'' x", izel_span::SourceId(0));
        let t0 = lex.next_token();
        assert_eq!(t0.kind, TokenKind::Char { terminated: false });
        let _ws1 = lex.next_token();
        let t1 = lex.next_token();
        assert_eq!(t1.kind, TokenKind::Byte { terminated: false });
        let _ws2 = lex.next_token();
        let t2 = lex.next_token();
        assert_eq!(t2.kind, TokenKind::Ident);
    }

    #[test]
    fn test_v0580_uppercase_radix_and_scientific_floats() {
        let mut lexer = Lexer::new(
            "0XFF 0B101 0O77 1e10 1.5E-3 2e+4 1eX",
            izel_span::SourceId(0),
        );
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            if t.kind == TokenKind::Eof {
                break;
            }
            if t.kind != TokenKind::Whitespace {
                toks.push(t.kind);
            }
        }
        assert_eq!(
            toks,
            vec![
                TokenKind::Int {
                    base: Base::Hexadecimal,
                    empty_int: false
                },
                TokenKind::Int {
                    base: Base::Binary,
                    empty_int: false
                },
                TokenKind::Int {
                    base: Base::Octal,
                    empty_int: false
                },
                TokenKind::Float,
                TokenKind::Float,
                TokenKind::Float,
                TokenKind::Int {
                    base: Base::Decimal,
                    empty_int: false
                },
                TokenKind::Ident,
            ]
        );
    }
}
