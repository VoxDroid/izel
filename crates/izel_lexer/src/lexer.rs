use crate::cursor::{Cursor, EOF_CHAR};
use crate::{Base, Token, TokenKind};
use izel_span::{BytePos, SourceId, Span};

pub struct Lexer<'a> {
    source: &'a str,
    cursor: Cursor<'a>,
    source_id: SourceId,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str, source_id: SourceId) -> Self {
        Self {
            source,
            cursor: Cursor::new(source),
            source_id,
        }
    }

    pub fn next_token(&mut self) -> Token {
        let start = self.pos();
        if self.cursor.is_eof() {
            return Token::new(TokenKind::Eof, self.make_span(start, start));
        }

        let first_char = self.cursor.first();

        // Handle whitespace
        if first_char.is_whitespace() {
            self.cursor.bump();
            self.cursor.eat_while(|c| c.is_whitespace());
            return Token::new(TokenKind::Whitespace, self.make_span(start, self.pos()));
        }

        // Handle comments
        if first_char == '/' {
            match self.cursor.second() {
                '/' => {
                    self.cursor.bump();
                    self.cursor.bump();
                    self.cursor.eat_while(|c| c != '\n' && c != EOF_CHAR);
                    return Token::new(TokenKind::Comment, self.make_span(start, self.pos()));
                }
                '~' => {
                    self.cursor.bump();
                    self.cursor.bump();
                    self.eat_multi_line_comment();
                    return Token::new(TokenKind::Comment, self.make_span(start, self.pos()));
                }
                _ => {}
            }
        }

        // Standard tokens
        let first = self.cursor.bump().unwrap();
        let kind = match first {
            // Sigils & Punctuation
            '~' => TokenKind::Tilde,
            '!' => {
                if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::NotEq
                } else {
                    TokenKind::Bang
                }
            }
            '@' => TokenKind::At,
            '|' => {
                if self.cursor.first() == '>' {
                    self.cursor.bump();
                    TokenKind::Pipe
                } else if self.cursor.first() == '|' {
                    self.cursor.bump();
                    TokenKind::Or
                } else {
                    TokenKind::Bar
                }
            }
            ':' => {
                if self.cursor.first() == ':' {
                    self.cursor.bump();
                    TokenKind::DoubleColon
                } else {
                    TokenKind::Colon
                }
            }
            '-' => {
                if self.cursor.first() == '>' {
                    self.cursor.bump();
                    TokenKind::Arrow
                } else if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::MinusEqual
                } else {
                    TokenKind::Minus
                }
            }
            '=' => {
                if self.cursor.first() == '>' {
                    self.cursor.bump();
                    TokenKind::FatArrow
                } else if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::EqEq
                } else {
                    TokenKind::Equal
                }
            }
            '.' => {
                if self.cursor.first() == '.' {
                    self.cursor.bump();
                    if self.cursor.first() == '=' {
                        self.cursor.bump();
                        TokenKind::DotDotEq
                    } else {
                        TokenKind::DotDot
                    }
                } else {
                    TokenKind::Dot
                }
            }
            '?' => {
                if self.cursor.first() == '?' {
                    self.cursor.bump();
                    TokenKind::QuestionQuestion
                } else {
                    TokenKind::Question
                }
            }
            '#' => TokenKind::Pound,
            '+' => {
                if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::PlusEqual
                } else {
                    TokenKind::Plus
                }
            }
            '*' => {
                if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::StarEqual
                } else {
                    TokenKind::Star
                }
            }
            '/' => {
                if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::SlashEqual
                } else {
                    TokenKind::Slash
                }
            }
            '%' => {
                if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::PercentEqual
                } else {
                    TokenKind::Percent
                }
            }
            '^' => TokenKind::Caret,
            '&' => {
                if self.cursor.first() == '~' {
                    self.cursor.bump();
                    TokenKind::AmpersandTilde
                } else if self.cursor.first() == '&' {
                    self.cursor.bump();
                    TokenKind::And
                } else {
                    TokenKind::Ampersand
                }
            }
            '<' => {
                if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::Le
                } else {
                    TokenKind::Lt
                }
            }
            '>' => {
                if self.cursor.first() == '=' {
                    self.cursor.bump();
                    TokenKind::Ge
                } else {
                    TokenKind::Gt
                }
            }
            '(' => TokenKind::OpenParen,
            ')' => TokenKind::CloseParen,
            '{' => TokenKind::OpenBrace,
            '}' => TokenKind::CloseBrace,
            '[' => TokenKind::OpenBracket,
            ']' => TokenKind::CloseBracket,
            ',' => TokenKind::Comma,
            ';' => TokenKind::Semicolon,

            // Identifiers, Keywords, Raw/Byte Strings
            c if is_ident_start(c) => self.lex_ident_or_keyword(first),

            // Numeric Literals
            c if c.is_ascii_digit() => self.lex_number(first),

            // Strings & Chars
            '"' => self.lex_string(),
            '\'' => self.lex_char(),
            '`' => self.lex_interpolated_string(),

            _ => TokenKind::Unknown,
        };

        let end = self.pos();
        Token::new(kind, self.make_span(start, end))
    }

    fn lex_ident_or_keyword(&mut self, first: char) -> TokenKind {
        let (_, text) = self.eat_ident_text(first);

        // Check for raw/byte prefixes (only treat `r#...` as raw string when `#*` is followed by `"`)
        if text == "r" && self.has_raw_string_prefix() {
            return self.lex_raw_string();
        }
        if text == "br" && self.has_raw_string_prefix() {
            return self.lex_raw_byte_string();
        }
        if text == "b" && (self.cursor.first() == '"' || self.cursor.first() == '\'') {
            let next = self.cursor.bump().unwrap();
            if next == '"' {
                return self.lex_byte_string();
            } else {
                return self.lex_byte_literal();
            }
        }

        match text {
            "forge" => TokenKind::Forge,
            "shape" => TokenKind::Shape,
            "scroll" => TokenKind::Scroll,
            "weave" => TokenKind::Weave,
            "ward" => TokenKind::Ward,
            "macro" => TokenKind::Macro,
            "echo" => TokenKind::Echo,
            "branch" => TokenKind::Branch,
            "given" => TokenKind::Given,
            "else" => TokenKind::Else,
            "loop" => TokenKind::Loop,
            "each" => TokenKind::Each,
            "while" => TokenKind::While,
            "break" => TokenKind::Break,
            "next" => TokenKind::Next,
            "give" => TokenKind::Give,
            "let" => TokenKind::Let,
            "raw" => TokenKind::Raw,
            "bridge" => TokenKind::Bridge,
            "flow" => TokenKind::Flow,
            "tide" => TokenKind::Tide,
            "zone" => TokenKind::Zone,
            "dual" => TokenKind::Dual,
            "seek" => TokenKind::Seek,
            "catch" => TokenKind::Catch,
            "draw" => TokenKind::Draw,
            "open" => TokenKind::Open,
            "hidden" => TokenKind::Hidden,
            "pkg" => TokenKind::Pkg,
            "pure" => TokenKind::Pure,
            "sole" => TokenKind::Sole,
            "self" => TokenKind::SelfKw,
            "Self" => TokenKind::SelfType,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "nil" => TokenKind::Nil,
            "as" => TokenKind::As,
            "in" => TokenKind::In,
            "of" => TokenKind::Of,
            "is" => TokenKind::Is,
            "not" => TokenKind::Not,
            "and" => TokenKind::And,
            "or" => TokenKind::Or,
            "comptime" => TokenKind::Comptime,
            "static" => TokenKind::Static,
            "extern" => TokenKind::Extern,
            "type" => TokenKind::Type,
            "alias" => TokenKind::Alias,
            "impl" => TokenKind::Impl,
            "for" => TokenKind::For,
            "bind" => TokenKind::Bind,
            _ => TokenKind::Ident,
        }
    }

    fn eat_ident_text(&mut self, first: char) -> (usize, &'a str) {
        let start = self.cursor.pos_within(self.source) - first.len_utf8();
        self.cursor.eat_while(is_ident_continue);
        let end = self.cursor.pos_within(self.source);
        (start, &self.source[start..end])
    }

    fn lex_number(&mut self, first: char) -> TokenKind {
        let mut base = Base::Decimal;
        if first == '0' {
            match self.cursor.first() {
                'x' | 'X' => {
                    self.cursor.bump();
                    base = Base::Hexadecimal;
                }
                'b' | 'B' => {
                    self.cursor.bump();
                    base = Base::Binary;
                }
                'o' | 'O' => {
                    self.cursor.bump();
                    base = Base::Octal;
                }
                _ => {}
            }
        }

        let mut has_digits = base == Base::Decimal;
        self.cursor.eat_while(|c| {
            let is_digit = match base {
                Base::Binary => matches!(c, '0' | '1'),
                Base::Octal => matches!(c, '0'..='7'),
                Base::Decimal => c.is_ascii_digit(),
                Base::Hexadecimal => c.is_ascii_hexdigit(),
            };
            if is_digit {
                has_digits = true;
            }
            is_digit || c == '_'
        });

        let mut is_float = false;
        if base == Base::Decimal
            && self.cursor.first() == '.'
            && self.cursor.second().is_ascii_digit()
        {
            is_float = true;
            self.cursor.bump();
            self.cursor.eat_while(|c| c.is_ascii_digit() || c == '_');
        }
        if base == Base::Decimal && matches!(self.cursor.first(), 'e' | 'E') {
            let has_exp = self.cursor.second().is_ascii_digit()
                || (matches!(self.cursor.second(), '+' | '-')
                    && self.cursor.third().is_ascii_digit());
            if has_exp {
                is_float = true;
                self.cursor.bump();
                if matches!(self.cursor.first(), '+' | '-') {
                    self.cursor.bump();
                }
                self.cursor.eat_while(|c| c.is_ascii_digit() || c == '_');
            }
        }
        if is_float {
            TokenKind::Float
        } else {
            TokenKind::Int {
                base,
                empty_int: !has_digits,
            }
        }
    }

    fn lex_string(&mut self) -> TokenKind {
        let mut terminated = false;
        let mut valid_escapes = true;
        while let Some(c) = self.cursor.bump() {
            if c == '"' {
                terminated = true;
                break;
            }
            if c == '\\' && !crate::string_reader::eat_escape(&mut self.cursor, true) {
                valid_escapes = false;
            }
        }
        TokenKind::Str {
            terminated: terminated && valid_escapes,
        }
    }
    fn lex_interpolated_string(&mut self) -> TokenKind {
        let mut terminated = false;
        let mut valid_escapes = true;
        let mut brace_depth: usize = 0;
        let mut prev_ident_char = false;
        let mut prev_was_b = false;
        while let Some(c) = self.cursor.bump() {
            if c == '`' {
                if brace_depth == 0 {
                    terminated = true;
                    break;
                }
                if !matches!(
                    self.lex_interpolated_string(),
                    TokenKind::InterpolatedStr { terminated: true }
                ) {
                    valid_escapes = false;
                }
                prev_ident_char = false;
                prev_was_b = false;
            } else if c == '{' {
                brace_depth += 1;
                prev_ident_char = false;
                prev_was_b = false;
            } else if c == '}' {
                if brace_depth == 0 {
                    valid_escapes = false;
                } else {
                    brace_depth -= 1;
                }
                prev_ident_char = false;
                prev_was_b = false;
            } else if brace_depth > 0
                && c == 'r'
                && (!prev_ident_char || prev_was_b)
                && self.has_raw_string_prefix()
            {
                let ok = if prev_was_b {
                    matches!(
                        self.lex_raw_byte_string(),
                        TokenKind::ByteStr { terminated: true }
                    )
                } else {
                    matches!(self.lex_raw_string(), TokenKind::Str { terminated: true })
                };
                if !ok {
                    valid_escapes = false;
                }
                prev_ident_char = false;
                prev_was_b = false;
            } else if brace_depth > 0 && c == '"' {
                let ok = if prev_was_b {
                    matches!(
                        self.lex_byte_string(),
                        TokenKind::ByteStr { terminated: true }
                    )
                } else {
                    matches!(self.lex_string(), TokenKind::Str { terminated: true })
                };
                if !ok {
                    valid_escapes = false;
                }
                prev_ident_char = false;
                prev_was_b = false;
            } else if brace_depth > 0 && c == '\'' {
                let ok = if prev_was_b {
                    matches!(
                        self.lex_byte_literal(),
                        TokenKind::Byte { terminated: true }
                    )
                } else {
                    matches!(self.lex_char(), TokenKind::Char { terminated: true })
                };
                if !ok {
                    valid_escapes = false;
                }
                prev_ident_char = false;
                prev_was_b = false;
            } else if brace_depth > 0 && c == '/' && self.cursor.first() == '/' {
                self.cursor.bump();
                self.cursor.eat_while(|ch| ch != '\n' && ch != EOF_CHAR);
                prev_ident_char = false;
                prev_was_b = false;
            } else if brace_depth > 0 && c == '/' && self.cursor.first() == '~' {
                self.cursor.bump();
                self.eat_multi_line_comment();
                prev_ident_char = false;
                prev_was_b = false;
            } else if brace_depth == 0 && c == '\\' {
                if matches!(self.cursor.first(), '{' | '}' | '`') {
                    self.cursor.bump();
                } else if !crate::string_reader::eat_escape(&mut self.cursor, true) {
                    valid_escapes = false;
                }
                prev_ident_char = false;
                prev_was_b = false;
            } else {
                prev_was_b = !prev_ident_char && c == 'b';
                prev_ident_char = c.is_alphanumeric() || c == '_';
            }
        }
        TokenKind::InterpolatedStr {
            terminated: terminated && valid_escapes,
        }
    }

    fn lex_byte_string(&mut self) -> TokenKind {
        let mut terminated = false;
        let mut valid_escapes = true;
        while let Some(c) = self.cursor.bump() {
            if c == '"' {
                terminated = true;
                break;
            }
            if c == '\\' {
                if !crate::string_reader::eat_escape(&mut self.cursor, false) {
                    valid_escapes = false;
                }
            } else if !c.is_ascii() {
                valid_escapes = false;
            }
        }
        TokenKind::ByteStr {
            terminated: terminated && valid_escapes,
        }
    }

    fn lex_char(&mut self) -> TokenKind {
        let mut terminated = false;
        if self.cursor.first() == '\'' {
            self.cursor.bump();
            return TokenKind::Char { terminated: false };
        }
        if matches!(self.cursor.first(), '\n' | '\r') {
            return TokenKind::Char { terminated: false };
        }
        if let Some(c) = self.cursor.bump() {
            let valid_escape = if c == '\\' {
                crate::string_reader::eat_escape(&mut self.cursor, true)
            } else {
                true
            };
            if self.cursor.first() == '\'' {
                self.cursor.bump();
                terminated = valid_escape;
            } else {
                while !matches!(self.cursor.first(), '\'' | '\n' | '\r' | EOF_CHAR) {
                    self.cursor.bump();
                }
                if self.cursor.first() == '\'' {
                    self.cursor.bump();
                }
            }
        }
        TokenKind::Char { terminated }
    }

    fn lex_byte_literal(&mut self) -> TokenKind {
        let mut terminated = false;
        if self.cursor.first() == '\'' {
            self.cursor.bump();
            return TokenKind::Byte { terminated: false };
        }
        if matches!(self.cursor.first(), '\n' | '\r') {
            return TokenKind::Byte { terminated: false };
        }
        if let Some(c) = self.cursor.bump() {
            let valid_escape = if c == '\\' {
                crate::string_reader::eat_escape(&mut self.cursor, false)
            } else {
                c.is_ascii()
            };
            if self.cursor.first() == '\'' {
                self.cursor.bump();
                terminated = valid_escape;
            } else {
                while !matches!(self.cursor.first(), '\'' | '\n' | '\r' | EOF_CHAR) {
                    self.cursor.bump();
                }
                if self.cursor.first() == '\'' {
                    self.cursor.bump();
                }
            }
        }
        TokenKind::Byte { terminated }
    }

    fn has_raw_string_prefix(&self) -> bool {
        let rest = self.cursor.as_str();
        let trimmed = rest.trim_start_matches('#');
        trimmed.starts_with('"')
    }

    fn lex_raw_string(&mut self) -> TokenKind {
        TokenKind::Str {
            terminated: self.lex_raw_string_body(false),
        }
    }

    fn lex_raw_byte_string(&mut self) -> TokenKind {
        TokenKind::ByteStr {
            terminated: self.lex_raw_string_body(true),
        }
    }

    fn lex_raw_string_body(&mut self, ascii_only: bool) -> bool {
        let mut hashes = 0;
        while self.cursor.first() == '#' {
            self.cursor.bump();
            hashes += 1;
        }
        self.cursor.bump(); // opening '"' guaranteed by has_raw_string_prefix()

        let mut terminated = false;
        let mut valid_chars = true;
        loop {
            match self.cursor.bump() {
                Some('"') => {
                    let mut closing_hashes = 0;
                    while self.cursor.first() == '#' && closing_hashes < hashes {
                        self.cursor.bump();
                        closing_hashes += 1;
                    }
                    if closing_hashes == hashes {
                        terminated = true;
                        break;
                    }
                }
                Some(c) => {
                    if ascii_only && !c.is_ascii() {
                        valid_chars = false;
                    }
                }
                None => break,
            }
        }
        terminated && valid_chars
    }

    fn eat_multi_line_comment(&mut self) {
        let mut depth = 1;
        while let Some(c) = self.cursor.bump() {
            match c {
                '/' if self.cursor.first() == '~' => {
                    self.cursor.bump();
                    depth += 1;
                }
                '~' if self.cursor.first() == '/' => {
                    self.cursor.bump();
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    fn pos(&self) -> BytePos {
        BytePos(self.cursor.pos_within(self.source) as u32)
    }

    fn make_span(&self, start: BytePos, end: BytePos) -> Span {
        Span::new(start, end, self.source_id)
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod v0302_lexer_tests {
    use super::*;
    use crate::cursor::Cursor;

    #[test]
    fn test_v0302_lexer_unit_100_percent_coverage() {
        // L222 (raw string r"..."), L375 (unterminated string hitting EOF), L432 (extra trailing # in raw string r#"a"##)
        for src in [
            "r\"hello\"",
            "r#\"hi\"##",
            "r#\"unterminated",
            "\"unterminated",
            "/~ unterminated block comment",
            "r",
        ] {
            let mut l = Lexer::new(src, SourceId(0));
            loop {
                let t = l.next_token();
                if t.kind == TokenKind::Eof {
                    break;
                }
            }
        }
        // cursor.rs L48: eat_while hitting is_eof() while pred still returns true
        let mut c = Cursor::new("abc");
        c.eat_while(|_| true);
        assert!(c.is_eof());
    }

    #[test]
    fn test_v0620_interpolated_string_nested_backtick() {
        let src = "`outer {`inner`}`";
        let mut lexer = Lexer::new(src, SourceId(0));
        let tok = lexer.next_token();
        assert_eq!(tok.kind, TokenKind::InterpolatedStr { terminated: true });
        assert_eq!(tok.span.hi.0 as usize, src.len());
    }

    #[test]
    fn test_v0630_interpolated_string_quoted_delimiters() {
        for src in [
            "`{\"}\"}`",
            "`{\"`\"}`",
            "`{'`'}`",
            "`{'}'}`",
            "`\"outside\" 'c' {a}`",
        ] {
            let mut lexer = Lexer::new(src, SourceId(0));
            let tok = lexer.next_token();
            assert_eq!(tok.kind, TokenKind::InterpolatedStr { terminated: true });
            assert_eq!(tok.span.hi.0 as usize, src.len());
        }
    }

    #[test]
    fn test_v0640_interpolated_string_skips_comments_inside_braces() {
        for src in [
            "`a/b`",
            "`{a / b}`",
            "`{1 // } `\n + 2}`",
            "`{1 /~ } ` ~/ + 2}`",
        ] {
            let mut lexer = Lexer::new(src, SourceId(0));
            let tok = lexer.next_token();
            assert_eq!(tok.kind, TokenKind::InterpolatedStr { terminated: true });
            assert_eq!(tok.span.hi.0 as usize, src.len());
        }
    }

    #[test]
    fn test_v0650_interpolated_string_raw_strings_inside_braces() {
        for src in [
            "`{r\"a\\\"}`",
            "`{r#\"a\"}`\"#}`",
            "`{bar\"x\" + _r\"y\"}`",
            "`{r + 1}`",
        ] {
            let mut lexer = Lexer::new(src, SourceId(0));
            let tok = lexer.next_token();
            assert_eq!(tok.kind, TokenKind::InterpolatedStr { terminated: true });
            assert_eq!(tok.span.hi.0 as usize, src.len());
        }
    }

    #[test]
    fn test_v0710_interpolated_string_raw_byte_strings() {
        for src in [
            r#"`prefix {br"a\"} suffix`"#,
            r##"`prefix {br#"a"}b"#} suffix`"##,
            r#"`prefix {xbr"ok"} suffix`"#,
        ] {
            let mut lexer = Lexer::new(src, SourceId(0));
            let tok = lexer.next_token();
            assert_eq!(tok.kind, TokenKind::InterpolatedStr { terminated: true });
            assert_eq!(tok.span.hi.0 as usize, src.len());
        }
    }

    #[test]
    fn test_v0760_raw_and_nested_byte_literals_validate_ascii() {
        // Direct raw byte string: valid ASCII vs non-ASCII
        let mut l_ok = Lexer::new(r##"br#"ok"#"##, SourceId(0));
        assert_eq!(
            l_ok.next_token().kind,
            TokenKind::ByteStr { terminated: true }
        );
        let mut l_bad = Lexer::new("br#\"é\"#", SourceId(0));
        assert_eq!(
            l_bad.next_token().kind,
            TokenKind::ByteStr { terminated: false }
        );

        // Nested byte string / byte literal / raw byte string inside interpolated strings
        for valid in [
            r#"`{b"ok"}`"#,
            r#"`{b'a'}`"#,
            r##"`{br#"ok"#}`"##,
            r#"`{r"é"}`"#,
        ] {
            let mut lexer = Lexer::new(valid, SourceId(0));
            assert_eq!(
                lexer.next_token().kind,
                TokenKind::InterpolatedStr { terminated: true },
                "expected valid for {valid}"
            );
        }
        for invalid in [
            "`{b\"é\"}`",
            "`{b'é'}`",
            "`{br#\"é\"#}`",
            r#"`{b"\u{41}"}`"#,
        ] {
            let mut lexer = Lexer::new(invalid, SourceId(0));
            assert_eq!(
                lexer.next_token().kind,
                TokenKind::InterpolatedStr { terminated: false },
                "expected invalid for {invalid}"
            );
        }
    }
}
