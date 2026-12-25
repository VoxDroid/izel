use crate::cursor::Cursor;

/// Consumes an escape sequence from the cursor and returns `true` when the escape is
/// syntactically valid, or `false` when it is unknown, truncated, or an invalid Unicode scalar.
/// Assumes the leading backslash has already been consumed.
pub fn eat_escape(cursor: &mut Cursor<'_>, allow_unicode: bool) -> bool {
    match cursor.bump() {
        Some('n') | Some('r') | Some('t') | Some('\\') | Some('\'') | Some('"') | Some('0') => true,
        Some('u') if allow_unicode && cursor.first() == '{' => {
            cursor.bump();
            let mut hex_digits = 0usize;
            let mut value: u32 = 0;
            let mut valid = cursor.first().is_ascii_hexdigit();
            while cursor.first().is_ascii_hexdigit() || cursor.first() == '_' {
                let ch = cursor.first();
                if let Some(d) = ch.to_digit(16) {
                    hex_digits += 1;
                    if hex_digits <= 6 {
                        value = (value << 4) | d;
                    } else {
                        valid = false;
                    }
                }
                cursor.bump();
            }
            if cursor.first() == '}' {
                cursor.bump();
                valid && char::from_u32(value).is_some()
            } else {
                false
            }
        }
        Some('x') if cursor.first().is_ascii_hexdigit() => {
            // \xHH hex escape requires two hex digits (<= 0x7F for Unicode literals)
            let hi = cursor.first().to_digit(16).unwrap_or(0);
            cursor.bump();
            if cursor.first().is_ascii_hexdigit() {
                let lo = cursor.first().to_digit(16).unwrap_or(0);
                cursor.bump();
                let value = (hi << 4) | lo;
                !allow_unicode || value <= 0x7F
            } else {
                false
            }
        }
        _ => {
            // Unknown or truncated escape - the bump already consumed the char after '\'
            false
        }
    }
}
