# Appendix A: Grammar Reference (Normative)

This appendix defines the normative grammar reference and operator precedence table for Izel v1.0.

The implementation parser (`crates/izel_parser`) and CST node model (`crates/izel_parser/src/cst.rs`)
are the conformance source for edge-case recovery details.

## Core EBNF Productions

```ebnf
source_file  ::= item* ;
item         ::= attribute* visibility?
                 ( forge_decl | shape_decl | scroll_decl | weave_decl
                 | dual_decl | ward_decl | echo_decl | alias_decl
                 | static_decl | extern_decl | macro_decl | bridge_decl )
               | impl_decl
               | draw_decl ;

visibility   ::= "open" | "hidden" | "pkg" ;
attribute    ::= "@" IDENT ( "(" expr_list? ")" )?
               | "#[" IDENT ( "(" expr_list? ")" )? "]" ;

forge_decl   ::= "forge" IDENT generic_params? "(" param_list? ")"
                 ( "->" type )? ( "!" effect_set )? ( block | ";" ) ;
shape_decl   ::= "shape" IDENT generic_params? "{" field_decl* "}" ;
scroll_decl  ::= "scroll" IDENT generic_params? "{" variant_decl* "}" ;
weave_decl   ::= "weave" IDENT generic_params? "{" item* "}" ;
impl_decl    ::= "impl" generic_params? ( type "for" )? type "{" item* "}" ;
ward_decl    ::= "ward" IDENT "{" item* "}" ;
draw_decl    ::= "draw" path ( "::" "*" )? ";"? ;
dual_decl    ::= "dual" IDENT "{" item* "}" ;
echo_decl    ::= "echo" IDENT ( ":" type )? "=" expr ";"? ;
alias_decl   ::= "alias" IDENT generic_params? "=" type ";"? ;
static_decl  ::= "static" "~"? IDENT ":" type ( "=" expr )? ";"? ;
extern_decl  ::= "extern" STRING? "{" forge_decl* "}" ;
macro_decl   ::= "macro" IDENT "(" param_list? ")" block ;
bridge_decl  ::= "bridge" STRING? "{" forge_decl* "}" ;
seek_expr    ::= "seek" block ( "catch" IDENT? block )? ;
bind_expr    ::= "bind" "(" param_list? ")" ( "->" type )? block ;
raw_expr     ::= "raw" block ;
tide_expr    ::= "tide" expr ;

block        ::= "{" stmt* expr? "}" ;
path         ::= IDENT ( ( "/" | "::" ) IDENT )* ; (* "/" for draw module paths, "::" for type/item paths *)
stmt         ::= let_stmt | assign_stmt | give_stmt | break_stmt | next_stmt
               | given_stmt | while_stmt | loop_stmt | each_stmt | for_stmt
               | zone_stmt | expr_stmt ;
let_stmt     ::= "let" "sole"? pattern ( ":" type )? ( "=" expr )? ";"? ;
give_stmt    ::= "give" expr? ";"? ;
break_stmt   ::= "break" expr? ";"? ;
next_stmt    ::= "next" ";"? ;
given_stmt   ::= "given" expr block ( "else" ( given_stmt | block ) )? ;
while_stmt   ::= "while" expr block ;
loop_stmt    ::= "loop" block ;
each_stmt    ::= "each" pattern "in" expr block ;
for_stmt     ::= "for" pattern "in" expr block ;
zone_stmt    ::= "zone" IDENT? block ;
branch_expr  ::= "branch" expr "{" ( pattern ( "if" expr )? "=>" expr ","? )* "}" ;
type         ::= "~"? ( path generic_args? | "[" type "]" | "*" "~"? type | "(" type_list? ")" "->" type | type "?" | type "!" ) ;
pattern      ::= "_" | literal | "~"? IDENT | path ( "(" pattern_list? ")" | "{" field_pattern_list? "}" )? | pattern "|" pattern ;

array_expr   ::= "[" ( expr ";" expr | expr ( "," expr )* ","? )? "]" ;
(* Repeat count must evaluate at compile time to an integer in 0..=256;
   counts > 1 require a Copy element type. *)
```

## Operator Precedence (Lowest to Highest)

| Precedence | Operators | Associativity |
|---|---|---|
| 1 | `|>` (pipeline) | Left |
| 2 | `??` (coalesce) | Left |
| 3 | `or` | Left |
| 4 | `and` | Left |
| 5 | `==`, `!=`, `is` | Left |
| 6 | `<`, `<=`, `>`, `>=` | Left |
| 7 | `|` | Left |
| 8 | `^` | Left |
| 9 | `&` | Left |
| 10 | `<<`, `>>` | Left |
| 11 | `+`, `-` | Left |
| 12 | `*`, `/`, `%` | Left |
| 13 | `as` (cast) | Left |
| 14 | Unary `-`, `not`, `~`, `*`, `&`, `&~` | Right (prefix) |
| 15 | Call `()`, Index `[]`, Member `.`, Path `::`, Struct literal `{}`, Try `?`, Cascade `!` | Left (postfix) |

## Recovery

Grammar conformance includes resilient recovery behavior:
- malformed productions SHOULD surface diagnostics,
- parser progress MUST continue where feasible,
- implementations MUST avoid panic for regular malformed source inputs.

Core references:
- [02-syntax.md](02-syntax.md)
- parser implementation in `crates/izel_parser`
