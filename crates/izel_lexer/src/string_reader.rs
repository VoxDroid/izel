use crate::cursor::Cursor;

/// Consumes an escape sequence from the cursor and returns `true` when the escape is
/// syntactically valid, or `false` when it is unknown or truncated.
/// Assumes the leading backslash has already been consumed.
pub fn eat_escape(cursor: &mut Cursor<'_>) -> bool {
    match cursor.bump() {
        Some('n') | Some('r') | Some('t') | Some('\\') | Some('\'') | Some('"') | Some('0') => true,
        Some('u') if cursor.first() == '{' => {
            cursor.bump();
            let mut hex_digits = 0usize;
            while cursor.first().is_ascii_hexdigit() || cursor.first() == '_' {
                if cursor.first().is_ascii_hexdigit() {
                    hex_digits += 1;
                }
                cursor.bump();
            }
            if cursor.first() == '}' {
                cursor.bump();
                hex_digits > 0
            } else {
                false
            }
        }
        Some('x') if cursor.first().is_ascii_hexdigit() => {
            // \xHH hex escape requires two hex digits
            cursor.bump();
            if cursor.first().is_ascii_hexdigit() {
                cursor.bump();
                true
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
