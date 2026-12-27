pub use izel_parser::eval::{eval_expr, ConstValue};

#[cfg(test)]
mod v0840_tests {
    use super::*;
    use izel_parser::ast::{BinaryOp, Expr, Literal};
    use std::collections::HashMap;

    #[test]
    fn test_v0840_typeck_eval_bytestr() {
        let ctx = HashMap::new();
        let expr = Expr::Literal(Literal::ByteStr(vec![0x80, 0xff]));
        assert_eq!(eval_expr(&expr, &ctx), ConstValue::Bytes(vec![0x80, 0xff]));
    }

    #[test]
    fn test_v0860_typeck_eval_unified_short_circuit_and_bytes() {
        let ctx = HashMap::new();
        let sc_and = Expr::Binary(
            BinaryOp::And,
            Box::new(Expr::Literal(Literal::Bool(false))),
            Box::new(Expr::Ident("unknown_var".to_string(), izel_span::Span::new(0, 0))),
        );
        assert_eq!(eval_expr(&sc_and, &ctx), ConstValue::Bool(false));

        let b_eq = Expr::Binary(
            BinaryOp::Eq,
            Box::new(Expr::Literal(Literal::ByteStr(vec![0x80]))),
            Box::new(Expr::Literal(Literal::ByteStr(vec![0x80]))),
        );
        assert_eq!(eval_expr(&b_eq, &ctx), ConstValue::Bool(true));
    }
}
