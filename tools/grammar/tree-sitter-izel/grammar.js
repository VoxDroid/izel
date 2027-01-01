module.exports = grammar({
  name: "izel",

  extras: ($) => [/[\s\uFEFF\u2060\u200B]/, $.line_comment, $.block_comment],

  word: ($) => $.identifier,

  conflicts: ($) => [
    [$.array_expr, $.index_expr],
  ],

  rules: {
    source_file: ($) => repeat($._item),

    _item: ($) =>
      choice(
        $.forge_decl,
        $.shape_decl,
        $.scroll_decl,
        $.weave_decl,
        $.impl_decl,
        $.dual_decl,
        $.alias_decl,
        $.echo_decl,
        $.macro_decl,
        $.static_decl,
        $.extern_decl,
        $.bridge_decl,
        $.ward_decl,
        $.draw_decl,
        $.statement,
      ),

    attribute: ($) =>
      choice(
        seq("@", $.identifier, optional(seq("(", optional(commaSep1($.expr)), ")"))),
        seq("#", "[", $.identifier, optional(seq("(", optional(commaSep1($.identifier)), ")")), "]"),
      ),

    bridge_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "bridge",
        optional($.string),
        "{",
        repeat($.forge_decl),
        "}",
      ),

    visibility: ($) => choice("open", "hidden", seq("pkg", optional(seq("(", $.path, ")")))),

    draw_path: ($) => seq($.identifier, repeat(seq(choice("::", "/"), $.identifier))),

    draw_decl: ($) =>
      seq("draw", choice($.string, seq($.draw_path, optional(seq(choice("::", "/"), "*")))), optional(";")),

    ward_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "ward",
        $.identifier,
        "{",
        repeat($._item),
        "}",
      ),

    shape_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "shape",
        $.identifier,
        optional($.type_params),
        "{",
        repeat($.field_decl),
        "}",
      ),

    field_decl: ($) => seq(optional($.visibility), $.identifier, ":", $.type_expr, optional(",")),

    scroll_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "scroll",
        $.identifier,
        optional($.type_params),
        "{",
        repeat($.variant_decl),
        "}",
      ),

    variant_decl: ($) =>
      seq(
        $.identifier,
        optional(seq("(", commaSep1($.type_expr), ")")),
        optional(","),
      ),

    weave_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "weave",
        $.identifier,
        optional($.type_params),
        "{",
        repeat($.forge_decl),
        "}",
      ),

    impl_decl: ($) =>
      seq(
        repeat($.attribute),
        "impl",
        optional($.type_params),
        $.type_expr,
        optional(seq("for", $.type_expr)),
        "{",
        repeat($.forge_decl),
        "}",
      ),

    dual_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "dual",
        $.identifier,
        "{",
        repeat($.field_decl),
        "}",
      ),

    echo_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "echo",
        $.identifier,
        optional(seq(":", $.type_expr)),
        "=",
        $.expr,
        optional(";"),
      ),

    macro_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        "macro",
        $.identifier,
        optional(seq("(", optional(commaSep1(seq(optional(".."), $.identifier))), ")")),
        $.block,
      ),

    alias_decl: ($) =>
      seq(
        optional($.visibility),
        "alias",
        $.identifier,
        optional($.type_params),
        "=",
        $.type_expr,
        optional(";"),
      ),

    static_decl: ($) =>
      seq(
        optional($.visibility),
        "static",
        optional("~"),
        $.identifier,
        ":",
        $.type_expr,
        optional(seq("=", $.expr)),
        optional(";"),
      ),

    extern_decl: ($) =>
      seq(
        "extern",
        optional($.string),
        "{",
        repeat($.forge_decl),
        "}",
      ),

    forge_decl: ($) =>
      seq(
        repeat($.attribute),
        optional($.visibility),
        optional("pure"),
        optional("comptime"),
        optional("flow"),
        "forge",
        $.identifier,
        optional($.type_params),
        "(",
        optional(commaSep1($.param)),
        ")",
        optional(seq("->", $.type_expr)),
        optional($.effect_list),
        choice($.block, ";"),
      ),

    type_params: ($) => seq("<", commaSep1($.identifier), ">"),

    param: ($) =>
      choice(
        seq(optional("&"), optional("~"), "self"),
        seq(optional("~"), $.identifier, ":", $.type_expr),
      ),

    type_expr: ($) =>
      choice(
        $.generic_type,
        $.path,
        $.optional_type,
        $.ref_type,
        $.slice_type,
      ),

    generic_type: ($) => prec(1, seq($.path, "<", commaSep1($.type_expr), ">")),

    optional_type: ($) => seq("?", $.type_expr),

    ref_type: ($) => seq("&", optional("~"), $.type_expr),

    slice_type: ($) => seq("[", $.type_expr, "]"),

    effect_list: ($) => repeat1(seq("!", $.identifier)),

    statement: ($) =>
      choice(
        $.let_stmt,
        $.assign_stmt,
        $.expr_stmt,
        $.given_stmt,
        $.while_stmt,
        $.loop_stmt,
        $.each_stmt,
        $.branch_stmt,
        $.zone_stmt,
        $.break_stmt,
        $.next_stmt,
        $.give_stmt,
      ),

    let_stmt: ($) =>
      seq(
        choice(seq("let", optional(choice("sole", "~"))), "~"),
        $.identifier,
        optional(seq(":", $.type_expr)),
        "=",
        $.expr,
        optional(";"),
      ),

    deref_lhs: ($) =>
      seq(
        "*",
        choice(
          $.deref_lhs,
          $.identifier,
          $.paren_expr,
          $.field_expr,
          $.index_expr,
          $.call_expr,
        ),
      ),

    assign_stmt: ($) =>
      seq(
        choice($.field_expr, $.index_expr, $.deref_lhs, $.identifier),
        choice("=", "+=", "-=", "*=", "/=", "%="),
        $.expr,
        optional(";"),
      ),

    give_stmt: ($) =>
      prec.right(seq("give", optional($.expr), optional(";"))),

    break_stmt: (_$) => prec.right(seq("break", optional(";"))),

    next_stmt: (_$) => prec.right(seq("next", optional(";"))),

    given_stmt: ($) =>
      seq(
        "given",
        $.expr,
        $.block,
        optional(seq("else", choice($.given_stmt, $.block))),
      ),

    while_stmt: ($) => seq("while", $.expr, $.block),

    loop_stmt: ($) => seq("loop", $.block),

    each_stmt: ($) => seq("each", $.identifier, "in", $.expr, $.block),

    branch_stmt: ($) =>
      seq("branch", $.expr, "{", repeat($.branch_arm), "}"),

    branch_arm: ($) => seq($.expr, "=>", choice($.block, $.expr), optional(",")),

    zone_stmt: ($) => seq("zone", $.identifier, $.block),

    expr_stmt: ($) => seq($.expr, optional(";")),

    expr: ($) =>
      choice(
        $.binary_expr,
        $.cast_expr,
        $.unary_expr,
        $.tide_expr,
        $.seek_expr,
        $.bind_expr,
        $.raw_expr,
        $.struct_expr,
        $.call_expr,
        $.field_expr,
        $.index_expr,
        $.array_expr,
        $.paren_expr,
        $.path,
        $.number,
        $.string,
        $.interpolated_string,
        $.char,
        $.byte,
        $.bool,
        $.nil,
        $.block,
      ),

    binary_expr: ($) =>
      choice(
        prec.left(1, seq($.expr, "|>", $.expr)),
        prec.left(2, seq($.expr, choice("..=", ".."), $.expr)),
        prec.left(2, seq($.expr, "??", $.expr)),
        prec.left(3, seq($.expr, choice("||", "or"), $.expr)),
        prec.left(4, seq($.expr, choice("&&", "and"), $.expr)),
        prec.left(5, seq($.expr, choice("==", "!=", "is"), $.expr)),
        prec.left(6, seq($.expr, choice("<", ">", "<=", ">="), $.expr)),
        prec.left(7, seq($.expr, "|", $.expr)),
        prec.left(8, seq($.expr, "^", $.expr)),
        prec.left(9, seq($.expr, "&", $.expr)),
        prec.left(10, seq($.expr, choice("<<", ">>"), $.expr)),
        prec.left(11, seq($.expr, choice("+", "-"), $.expr)),
        prec.left(12, seq($.expr, choice("*", "/", "%"), $.expr)),
      ),

    cast_expr: ($) => prec.left(13, seq($.expr, "as", $.type_expr)),

    unary_expr: ($) => prec.right(14, seq(choice("-", "!", "not", "~", "&", "*"), $.expr)),

    tide_expr: ($) => prec.right(14, seq("tide", $.expr)),

    seek_expr: ($) => seq("seek", $.block, optional(seq("catch", optional($.identifier), $.block))),

    bind_expr: ($) => seq("bind", "(", optional(commaSep1($.param)), ")", optional(seq("->", $.type_expr)), $.block),

    raw_expr: ($) => seq("raw", $.block),

    field_expr: ($) => prec.left(15, seq($.expr, ".", $.identifier)),

    index_expr: ($) => prec.left(15, seq($.expr, "[", $.expr, "]")),

    call_expr: ($) =>
      prec.left(16, seq(choice($.call_expr, $.field_expr, $.index_expr, $.paren_expr, $.path), "(", optional(commaSep1($.expr)), ")")),

    array_expr: ($) =>
      seq(
        "[",
        optional(choice(seq($.expr, ";", $.expr), seq(commaSep1($.expr), optional(",")))),
        "]",
      ),

    struct_field: ($) => seq($.identifier, ":", $.expr),

    struct_expr: ($) =>
      prec(1, seq($.path, "{", optional(seq(commaSep1($.struct_field), optional(","))), "}")),

    paren_expr: ($) => seq("(", $.expr, ")"),

    block: ($) => seq("{", repeat($.statement), "}"),

    path: ($) =>
      seq(
        choice($.identifier, "self", "Self", "pkg", "sole"),
        optional(seq("::", "<", commaSep1($.type_expr), ">")),
        repeat(seq("::", $.identifier, optional(seq("::", "<", commaSep1($.type_expr), ">")))),
      ),

    line_comment: (_$) => token(seq("//", /.*/)),

    block_comment: (_$) => token(seq("/~", /([^~]|~+[^~/])*/, /~+\//)),

    identifier: (_$) => /[A-Za-z_][A-Za-z0-9_]*/,

    number: (_$) =>
      token(
        choice(
          /0[xX][0-9a-fA-F][0-9a-fA-F_]*/,
          /0[bB][01][01_]*/,
          /0[oO][0-7][0-7_]*/,
          /[0-9][0-9_]*\.[0-9][0-9_]*([eE][+-]?[0-9_]+)?/,
          /[0-9][0-9_]*([eE][+-]?[0-9_]+)?/,
        ),
      ),

    string: (_$) =>
      token(
        choice(
          /b?r###"[\s\S]*?"###/,
          /b?r##"[\s\S]*?"##/,
          /b?r#"[\s\S]*?"#/,
          /b?r"[^"]*"/,
          /b?"([^"\\]|\\.)*"/,
        ),
      ),

    interpolated_string: (_$) => token(/`([^`\\]|\\.)*`/),

    char: (_$) => token(/'([^'\\]|\\.)'/),

    byte: (_$) => token(/b'([^'\\]|\\.)'/),

    bool: (_$) => choice("true", "false"),

    nil: (_$) => "nil",
  },
});

function commaSep1(rule) {
  return seq(rule, repeat(seq(",", rule)));
}
