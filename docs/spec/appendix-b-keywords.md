# Appendix B: Keyword Reference (Normative)

The Izel v1.0 keyword set is defined by the lexer in `crates/izel_lexer/src/lexer.rs` (51 reserved keywords).

## Complete Reserved Keyword List

- **Declarations & Modules**: `forge`, `shape`, `scroll`, `weave`, `ward`, `draw`, `dual`, `echo`, `alias`, `type`, `static`, `let`, `macro`, `impl`, `for`, `of`, `as`, `bind`
- **Modifiers & Visibility**: `open`, `hidden`, `pkg`, `pure`, `sole`, `comptime`, `extern`, `raw`, `bridge`
- **Control Flow**: `given`, `else`, `loop`, `while`, `each`, `in`, `branch`, `stop`, `skip`, `give`, `defer`
- **Effects, Zones & Async**: `zone`, `flow`, `tide`, `effect`, `with`, `handler`, `resume`, `perform`
- **Literals & Self**: `true`, `false`, `nil`, `self`, `Self`

## Reservation Rules

Keywords are reserved unless explicitly documented as contextual.
Future editions MAY promote reserved words to active keywords but SHOULD provide migration notes.

Primary sources:
- [01-lexical.md](01-lexical.md)
- `crates/izel_lexer/src/lexer.rs`
