; Keywords
[
  "forge"
  "shape"
  "type"
  "scroll"
  "weave"
  "impl"
  "dual"
  "alias"
  "static"
  "extern"
  "ward"
  "draw"
  "flow"
  "open"
  "hidden"
  "for"
  "given"
  "else"
  "while"
  "loop"
  "each"
  "in"
  "of"
  "branch"
  "zone"
  "let"
  "give"
  "break"
  "next"
  "as"
  "tide"
  "seek"
  "and"
  "or"
  "is"
  "catch"
  "bridge"
  "echo"
  "macro"
  "bind"
  "raw"
  "pkg"
  "pure"
  "comptime"
  "not"
  "sole"
  "self"
  "Self"
] @keyword

; Builtin constants
(bool) @constant.builtin
(nil) @constant.builtin

; Attributes
(attribute) @attribute

; Types and identifiers
(type_expr (path (identifier) @type))
(forge_decl (identifier) @function)
(call_expr (path (identifier) @function.call))
(field_decl (identifier) @property)

; Literals
(number) @number
(string) @string
(interpolated_string) @string
(char) @character
(byte) @character

; Comments
(line_comment) @comment
(block_comment) @comment

; Operators
[
  "|>"
  "??"
  ".."
  "..="
  "=>"
  "->"
  "=="
  "!="
  "<="
  ">="
  "&&"
  "||"
  "<<"
  ">>"
  "+"
  "-"
  "*"
  "/"
  "%"
  "&"
  "|"
  "^"
  "!"
  "~"
] @operator

; Builtin primitive types
((identifier) @type.builtin
  (#match? @type.builtin "^(int|uint|i8|i16|i32|i64|i128|u8|u16|u32|u64|u128|isize|usize|f32|f64|bool|char|str|void)$"))
