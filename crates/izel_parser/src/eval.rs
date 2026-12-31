use crate::ast::{BinaryOp, Expr, Literal, Pattern, Stmt, UnaryOp};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum ConstValue {
    Int(i128),
    Float(f64),
    Bool(bool),
    String(String),
    Bytes(Vec<u8>),
    Nil,
    Unknown,
}

pub fn eval_expr(expr: &Expr, context: &HashMap<String, ConstValue>) -> ConstValue {
    let mut scoped = context.clone();
    let mut mutables = std::collections::HashSet::new();
    eval_expr_in_scope(expr, &mut scoped, &mut mutables)
}

fn normalize_cast_int(v: i128, bits: u32, is_unsigned: bool) -> i128 {
    if bits == 128 {
        return v;
    }
    let mask = (1u128 << bits) - 1;
    let masked = (v as u128) & mask;
    if is_unsigned {
        masked as i128
    } else {
        let sign = 1u128 << (bits - 1);
        if (masked & sign) != 0 {
            (masked | !mask) as i128
        } else {
            masked as i128
        }
    }
}

fn eval_cast(val: ConstValue, ty: &crate::ast::Type) -> ConstValue {
    let name = match ty {
        crate::ast::Type::Prim(s) => s.as_str(),
        crate::ast::Type::Path(segs, args) if segs.len() == 1 && args.is_empty() => {
            segs[0].as_str()
        }
        _ => return ConstValue::Unknown,
    };
    enum Target {
        Int(u32, bool),
        Float(bool), // true = f32
        Bool,
    }
    let target = match name {
        "i8" => Target::Int(8, false),
        "i16" => Target::Int(16, false),
        "i32" | "int" => Target::Int(32, false),
        "i64" | "isize" => Target::Int(64, false),
        "i128" => Target::Int(128, false),
        "u8" | "byte" => Target::Int(8, true),
        "u16" => Target::Int(16, true),
        "u32" | "char" => Target::Int(32, true),
        "u64" | "usize" => Target::Int(64, true),
        "u128" => Target::Int(128, true),
        "f32" => Target::Float(true),
        "f64" | "float" => Target::Float(false),
        "bool" => Target::Bool,
        _ => return ConstValue::Unknown,
    };
    match (val, target) {
        (ConstValue::Int(n), Target::Int(bits, unsigned)) => {
            ConstValue::Int(normalize_cast_int(n, bits, unsigned))
        }
        (ConstValue::Int(n), Target::Float(is_f32)) => {
            let f = if is_f32 { (n as f32) as f64 } else { n as f64 };
            ConstValue::Float(f)
        }
        (ConstValue::Int(n), Target::Bool) => ConstValue::Bool(n != 0),
        (ConstValue::Float(f), Target::Int(bits, unsigned)) if f.is_finite() => {
            ConstValue::Int(normalize_cast_int(f as i128, bits, unsigned))
        }
        (ConstValue::Float(f), Target::Float(is_f32)) if f.is_finite() => {
            let out = if is_f32 { (f as f32) as f64 } else { f };
            if out.is_finite() {
                ConstValue::Float(out)
            } else {
                ConstValue::Unknown
            }
        }
        (ConstValue::Float(f), Target::Bool) => ConstValue::Bool(f != 0.0),
        (ConstValue::Bool(b), Target::Int(_, _)) => ConstValue::Int(i128::from(b)),
        (ConstValue::Bool(b), Target::Float(_)) => ConstValue::Float(if b { 1.0 } else { 0.0 }),
        (ConstValue::Bool(b), Target::Bool) => ConstValue::Bool(b),
        _ => ConstValue::Unknown,
    }
}

fn eval_expr_in_scope(
    expr: &Expr,
    context: &mut HashMap<String, ConstValue>,
    mutables: &mut std::collections::HashSet<String>,
) -> ConstValue {
    match expr {
        Expr::Literal(lit) => match lit {
            Literal::Int(i) => ConstValue::Int(*i),
            Literal::Float(f) => ConstValue::Float(*f),
            Literal::Bool(b) => ConstValue::Bool(*b),
            Literal::Str(s) => ConstValue::String(s.clone()),
            Literal::ByteStr(b) => ConstValue::Bytes(b.clone()),
            Literal::Nil => ConstValue::Nil,
        },
        Expr::Ident(name, _) => context.get(name).cloned().unwrap_or(ConstValue::Unknown),
        Expr::Path(segs, args) if segs.len() == 1 && args.is_empty() => context
            .get(&segs[0])
            .cloned()
            .unwrap_or(ConstValue::Unknown),
        Expr::Block(block) => eval_block(block, context, mutables),
        Expr::Given {
            cond,
            then_block,
            else_expr,
        } => match eval_expr_in_scope(cond, context, mutables) {
            ConstValue::Bool(true) => eval_block(then_block, context, mutables),
            ConstValue::Bool(false) => {
                if let Some(e) = else_expr {
                    eval_expr_in_scope(e, context, mutables)
                } else {
                    ConstValue::Nil
                }
            }
            _ => ConstValue::Unknown,
        },
        Expr::Binary(op, left, right) => {
            let lv = eval_expr_in_scope(left, context, mutables);
            if *op == BinaryOp::And && matches!(lv, ConstValue::Bool(false)) {
                return ConstValue::Bool(false);
            }
            if *op == BinaryOp::Or && matches!(lv, ConstValue::Bool(true)) {
                return ConstValue::Bool(true);
            }
            let rv = eval_expr_in_scope(right, context, mutables);
            match (lv, rv) {
                (ConstValue::Int(l), ConstValue::Int(r)) => match op {
                    BinaryOp::Add => ConstValue::Int(l.wrapping_add(r)),
                    BinaryOp::Sub => ConstValue::Int(l.wrapping_sub(r)),
                    BinaryOp::Mul => ConstValue::Int(l.wrapping_mul(r)),
                    BinaryOp::Div => {
                        if r != 0 {
                            l.checked_div(r)
                                .map_or(ConstValue::Unknown, ConstValue::Int)
                        } else {
                            ConstValue::Unknown
                        }
                    }
                    BinaryOp::Rem => {
                        if r != 0 {
                            l.checked_rem(r)
                                .map_or(ConstValue::Unknown, ConstValue::Int)
                        } else {
                            ConstValue::Unknown
                        }
                    }
                    BinaryOp::BitAnd => ConstValue::Int(l & r),
                    BinaryOp::BitOr => ConstValue::Int(l | r),
                    BinaryOp::BitXor => ConstValue::Int(l ^ r),
                    BinaryOp::Shl => {
                        if (0..128).contains(&r) {
                            ConstValue::Int(l.wrapping_shl(r as u32))
                        } else {
                            ConstValue::Unknown
                        }
                    }
                    BinaryOp::Shr => {
                        if (0..128).contains(&r) {
                            ConstValue::Int(l.wrapping_shr(r as u32))
                        } else {
                            ConstValue::Unknown
                        }
                    }
                    BinaryOp::Eq => ConstValue::Bool(l == r),
                    BinaryOp::Ne => ConstValue::Bool(l != r),
                    BinaryOp::Lt => ConstValue::Bool(l < r),
                    BinaryOp::Gt => ConstValue::Bool(l > r),
                    BinaryOp::Le => ConstValue::Bool(l <= r),
                    BinaryOp::Ge => ConstValue::Bool(l >= r),
                    _ => ConstValue::Unknown,
                },
                (ConstValue::Float(l), ConstValue::Float(r)) => {
                    let finite = |v: f64| {
                        if v.is_finite() {
                            ConstValue::Float(v)
                        } else {
                            ConstValue::Unknown
                        }
                    };
                    match op {
                        BinaryOp::Add => finite(l + r),
                        BinaryOp::Sub => finite(l - r),
                        BinaryOp::Mul => finite(l * r),
                        BinaryOp::Div => {
                            if r != 0.0 {
                                finite(l / r)
                            } else {
                                ConstValue::Unknown
                            }
                        }
                        BinaryOp::Rem => {
                            if r != 0.0 {
                                finite(l % r)
                            } else {
                                ConstValue::Unknown
                            }
                        }
                        BinaryOp::Eq => ConstValue::Bool(l == r),
                        BinaryOp::Ne => ConstValue::Bool(l != r),
                        BinaryOp::Lt => ConstValue::Bool(l < r),
                        BinaryOp::Gt => ConstValue::Bool(l > r),
                        BinaryOp::Le => ConstValue::Bool(l <= r),
                        BinaryOp::Ge => ConstValue::Bool(l >= r),
                        _ => ConstValue::Unknown,
                    }
                }
                (ConstValue::Bool(l), ConstValue::Bool(r)) => match op {
                    BinaryOp::And => {
                        let _ = l;
                        ConstValue::Bool(r)
                    }
                    BinaryOp::Or => {
                        let _ = l;
                        ConstValue::Bool(r)
                    }
                    BinaryOp::Eq => ConstValue::Bool(l == r),
                    BinaryOp::Ne => ConstValue::Bool(l != r),
                    _ => ConstValue::Unknown,
                },
                (ConstValue::String(l), ConstValue::String(r)) => match op {
                    BinaryOp::Add => ConstValue::String(format!("{}{}", l, r)),
                    BinaryOp::Eq => ConstValue::Bool(l == r),
                    BinaryOp::Ne => ConstValue::Bool(l != r),
                    BinaryOp::Lt => ConstValue::Bool(l < r),
                    BinaryOp::Gt => ConstValue::Bool(l > r),
                    BinaryOp::Le => ConstValue::Bool(l <= r),
                    BinaryOp::Ge => ConstValue::Bool(l >= r),
                    _ => ConstValue::Unknown,
                },
                (ConstValue::Bytes(mut l), ConstValue::Bytes(r)) => match op {
                    BinaryOp::Add => {
                        l.extend_from_slice(&r);
                        ConstValue::Bytes(l)
                    }
                    BinaryOp::Eq => ConstValue::Bool(l == r),
                    BinaryOp::Ne => ConstValue::Bool(l != r),
                    BinaryOp::Lt => ConstValue::Bool(l < r),
                    BinaryOp::Gt => ConstValue::Bool(l > r),
                    BinaryOp::Le => ConstValue::Bool(l <= r),
                    BinaryOp::Ge => ConstValue::Bool(l >= r),
                    _ => ConstValue::Unknown,
                },
                (ConstValue::Nil, ConstValue::Nil) => match op {
                    BinaryOp::Eq => ConstValue::Bool(true),
                    BinaryOp::Ne => ConstValue::Bool(false),
                    _ => ConstValue::Unknown,
                },
                _ => ConstValue::Unknown,
            }
        }
        Expr::Unary(op, inner) => {
            let v = eval_expr_in_scope(inner, context, mutables);
            match v {
                ConstValue::Int(i) => match op {
                    UnaryOp::Neg => ConstValue::Int(i.wrapping_neg()),
                    UnaryOp::BitNot => ConstValue::Int(!i),
                    _ => ConstValue::Unknown,
                },
                ConstValue::Float(f) => match op {
                    UnaryOp::Neg if f.is_finite() => ConstValue::Float(-f),
                    _ => ConstValue::Unknown,
                },
                ConstValue::Bool(b) => match op {
                    UnaryOp::Not => ConstValue::Bool(!b),
                    _ => ConstValue::Unknown,
                },
                _ => ConstValue::Unknown,
            }
        }
        Expr::Cast(inner, ty) => {
            let v = eval_expr_in_scope(inner, context, mutables);
            eval_cast(v, ty)
        }
        _ => ConstValue::Unknown,
    }
}

fn eval_block(
    block: &crate::ast::Block,
    context: &mut HashMap<String, ConstValue>,
    mutables: &mut std::collections::HashSet<String>,
) -> ConstValue {
    let mut saved_bindings: Vec<(String, Option<ConstValue>, bool)> = Vec::new();
    let mut shadowed = std::collections::HashSet::new();

    let restore = |context: &mut HashMap<String, ConstValue>,
                   mutables: &mut std::collections::HashSet<String>,
                   saved: Vec<(String, Option<ConstValue>, bool)>| {
        for (name, prev_val, was_mut) in saved.into_iter().rev() {
            match prev_val {
                Some(v) => {
                    context.insert(name.clone(), v);
                }
                None => {
                    context.remove(&name);
                }
            }
            if was_mut {
                mutables.insert(name);
            } else {
                mutables.remove(&name);
            }
        }
    };

    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { pat, init, .. } => {
                let Some(init_expr) = init else {
                    restore(context, mutables, saved_bindings);
                    return ConstValue::Unknown;
                };

                let value = eval_expr_in_scope(init_expr, context, mutables);
                if value == ConstValue::Unknown {
                    restore(context, mutables, saved_bindings);
                    return ConstValue::Unknown;
                }

                if let Pattern::Ident(name, is_mut, _) = pat {
                    if shadowed.insert(name.clone()) {
                        saved_bindings.push((
                            name.clone(),
                            context.get(name).cloned(),
                            mutables.contains(name),
                        ));
                    }
                    context.insert(name.clone(), value);
                    if *is_mut {
                        mutables.insert(name.clone());
                    } else {
                        mutables.remove(name);
                    }
                } else {
                    restore(context, mutables, saved_bindings);
                    return ConstValue::Unknown;
                }
            }
            Stmt::Assign { target, expr, .. } => {
                let value = eval_expr_in_scope(expr, context, mutables);
                if value == ConstValue::Unknown {
                    restore(context, mutables, saved_bindings);
                    return ConstValue::Unknown;
                }

                if let Expr::Ident(name, _) = target {
                    if context.contains_key(name) && mutables.contains(name) {
                        context.insert(name.clone(), value);
                    } else {
                        restore(context, mutables, saved_bindings);
                        return ConstValue::Unknown;
                    }
                } else {
                    restore(context, mutables, saved_bindings);
                    return ConstValue::Unknown;
                }
            }
            Stmt::Expr(expr) => {
                if eval_expr_in_scope(expr, context, mutables) == ConstValue::Unknown {
                    restore(context, mutables, saved_bindings);
                    return ConstValue::Unknown;
                }
            }
        }
    }

    let res = if let Some(expr) = &block.expr {
        eval_expr_in_scope(expr, context, mutables)
    } else {
        ConstValue::Nil
    };
    restore(context, mutables, saved_bindings);
    res
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::{eval_expr, ConstValue};
    use crate::ast::{BinaryOp, Block, Expr, Literal, Pattern, Stmt, UnaryOp};
    use izel_span::Span;

    #[test]
    fn eval_supports_float_and_string_ops() {
        let ctx = std::collections::HashMap::new();
        let float_add = Expr::Binary(
            BinaryOp::Add,
            Box::new(Expr::Literal(Literal::Float(1.5))),
            Box::new(Expr::Literal(Literal::Float(2.5))),
        );
        let str_add = Expr::Binary(
            BinaryOp::Add,
            Box::new(Expr::Literal(Literal::Str("iz".to_string()))),
            Box::new(Expr::Literal(Literal::Str("el".to_string()))),
        );

        assert_eq!(eval_expr(&float_add, &ctx), ConstValue::Float(4.0));
        assert_eq!(
            eval_expr(&str_add, &ctx),
            ConstValue::String("izel".to_string())
        );
    }

    #[test]
    fn eval_supports_given_and_block_scopes() {
        let ctx = std::collections::HashMap::new();
        let block = Block {
            stmts: vec![Stmt::Let {
                pat: Pattern::Ident("x".to_string(), false, Span::dummy()),
                ty: None,
                init: Some(Expr::Literal(Literal::Int(7))),
                span: Span::dummy(),
            }],
            expr: Some(Box::new(Expr::Ident("x".to_string(), Span::dummy()))),
            span: Span::dummy(),
        };
        let given = Expr::Given {
            cond: Box::new(Expr::Literal(Literal::Bool(true))),
            then_block: block,
            else_expr: Some(Box::new(Expr::Literal(Literal::Int(0)))),
        };

        assert_eq!(eval_expr(&given, &ctx), ConstValue::Int(7));
    }

    #[test]
    fn eval_supports_bitwise_and_unary_ops() {
        let ctx = std::collections::HashMap::new();
        let bit = Expr::Binary(
            BinaryOp::BitAnd,
            Box::new(Expr::Literal(Literal::Int(6))),
            Box::new(Expr::Literal(Literal::Int(3))),
        );
        let unary = Expr::Unary(UnaryOp::BitNot, Box::new(Expr::Literal(Literal::Int(0))));

        assert_eq!(eval_expr(&bit, &ctx), ConstValue::Int(2));
        assert_eq!(eval_expr(&unary, &ctx), ConstValue::Int(!0));
    }

    #[test]
    fn eval_covers_unknown_and_guard_branches() {
        let ctx = std::collections::HashMap::new();

        let int_div_zero = Expr::Binary(
            BinaryOp::Div,
            Box::new(Expr::Literal(Literal::Int(8))),
            Box::new(Expr::Literal(Literal::Int(0))),
        );
        assert_eq!(eval_expr(&int_div_zero, &ctx), ConstValue::Unknown);

        let int_rem_zero = Expr::Binary(
            BinaryOp::Rem,
            Box::new(Expr::Literal(Literal::Int(8))),
            Box::new(Expr::Literal(Literal::Int(0))),
        );
        assert_eq!(eval_expr(&int_rem_zero, &ctx), ConstValue::Unknown);

        let shl_oob = Expr::Binary(
            BinaryOp::Shl,
            Box::new(Expr::Literal(Literal::Int(1))),
            Box::new(Expr::Literal(Literal::Int(128))),
        );
        assert_eq!(eval_expr(&shl_oob, &ctx), ConstValue::Unknown);

        let shr_oob = Expr::Binary(
            BinaryOp::Shr,
            Box::new(Expr::Literal(Literal::Int(1))),
            Box::new(Expr::Literal(Literal::Int(128))),
        );
        assert_eq!(eval_expr(&shr_oob, &ctx), ConstValue::Unknown);

        let float_div_zero = Expr::Binary(
            BinaryOp::Div,
            Box::new(Expr::Literal(Literal::Float(1.0))),
            Box::new(Expr::Literal(Literal::Float(0.0))),
        );
        assert_eq!(eval_expr(&float_div_zero, &ctx), ConstValue::Unknown);

        let given_false_no_else = Expr::Given {
            cond: Box::new(Expr::Literal(Literal::Bool(false))),
            then_block: Block {
                stmts: vec![],
                expr: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                span: Span::dummy(),
            },
            else_expr: None,
        };
        assert_eq!(eval_expr(&given_false_no_else, &ctx), ConstValue::Nil);

        let unsupported_unary_for_bool =
            Expr::Unary(UnaryOp::Neg, Box::new(Expr::Literal(Literal::Bool(true))));
        assert_eq!(
            eval_expr(&unsupported_unary_for_bool, &ctx),
            ConstValue::Unknown
        );

        let block_with_missing_init = Expr::Block(Block {
            stmts: vec![Stmt::Let {
                pat: Pattern::Ident("x".to_string(), false, Span::dummy()),
                ty: None,
                init: None,
                span: Span::dummy(),
            }],
            expr: Some(Box::new(Expr::Ident("x".to_string(), Span::dummy()))),
            span: Span::dummy(),
        });
        assert_eq!(
            eval_expr(&block_with_missing_init, &ctx),
            ConstValue::Unknown
        );

        let block_with_non_ident_pattern = Expr::Block(Block {
            stmts: vec![Stmt::Let {
                pat: Pattern::Tuple(vec![]),
                ty: None,
                init: Some(Expr::Literal(Literal::Int(1))),
                span: Span::dummy(),
            }],
            expr: None,
            span: Span::dummy(),
        });
        assert_eq!(
            eval_expr(&block_with_non_ident_pattern, &ctx),
            ConstValue::Unknown
        );

        // Short-circuit branches of BinaryOp::And and BinaryOp::Or (L115-116)
        let and_false = Expr::Binary(
            BinaryOp::And,
            Box::new(Expr::Literal(Literal::Bool(false))),
            Box::new(Expr::Literal(Literal::Bool(true))),
        );
        assert_eq!(eval_expr(&and_false, &ctx), ConstValue::Bool(false));
        let or_true = Expr::Binary(
            BinaryOp::Or,
            Box::new(Expr::Literal(Literal::Bool(true))),
            Box::new(Expr::Literal(Literal::Bool(false))),
        );
        assert_eq!(eval_expr(&or_true, &ctx), ConstValue::Bool(true));
    }

    #[test]
    fn test_v0840_eval_bytestr_literal() {
        let ctx = std::collections::HashMap::new();
        let expr = Expr::Literal(Literal::ByteStr(vec![0x80, 0xff, b'A']));
        assert_eq!(
            eval_expr(&expr, &ctx),
            ConstValue::Bytes(vec![0x80, 0xff, b'A'])
        );
    }

    #[test]
    fn test_v0860_eval_bytes_binary_ops() {
        let ctx = std::collections::HashMap::new();
        let b1 = Box::new(Expr::Literal(Literal::ByteStr(vec![0x80, 0x01])));
        let b2 = Box::new(Expr::Literal(Literal::ByteStr(vec![0xff])));
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Add, b1.clone(), b2.clone()), &ctx),
            ConstValue::Bytes(vec![0x80, 0x01, 0xff])
        );
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Eq, b1.clone(), b1.clone()), &ctx),
            ConstValue::Bool(true)
        );
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Ne, b1.clone(), b2.clone()), &ctx),
            ConstValue::Bool(true)
        );
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Sub, b1, b2), &ctx),
            ConstValue::Unknown
        );
    }

    #[test]
    fn test_v0870_eval_float_rem_and_bytes_ordering() {
        let ctx = std::collections::HashMap::new();
        assert_eq!(
            eval_expr(
                &Expr::Binary(
                    BinaryOp::Rem,
                    Box::new(Expr::Literal(Literal::Float(5.5))),
                    Box::new(Expr::Literal(Literal::Float(2.0))),
                ),
                &ctx
            ),
            ConstValue::Float(1.5)
        );
        assert_eq!(
            eval_expr(
                &Expr::Binary(
                    BinaryOp::Rem,
                    Box::new(Expr::Literal(Literal::Float(5.5))),
                    Box::new(Expr::Literal(Literal::Float(0.0))),
                ),
                &ctx
            ),
            ConstValue::Unknown
        );
        let b1 = Box::new(Expr::Literal(Literal::ByteStr(vec![0x01, 0x02])));
        let b2 = Box::new(Expr::Literal(Literal::ByteStr(vec![0x01, 0x03])));
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Lt, b1.clone(), b2.clone()), &ctx),
            ConstValue::Bool(true)
        );
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Gt, b1.clone(), b2.clone()), &ctx),
            ConstValue::Bool(false)
        );
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Le, b1.clone(), b1.clone()), &ctx),
            ConstValue::Bool(true)
        );
        assert_eq!(
            eval_expr(&Expr::Binary(BinaryOp::Ge, b2, b1), &ctx),
            ConstValue::Bool(true)
        );
    }

    #[test]
    fn test_v0910_nested_block_restores_shadowed_outer_mut_and_propagates_mutation() {
        let mut ctx = std::collections::HashMap::new();
        ctx.insert("outer".to_string(), ConstValue::Int(1));
        let sp = izel_span::Span::dummy();
        let inner = Expr::Block(Block {
            stmts: vec![Stmt::Let {
                pat: Pattern::Ident("x".into(), false, sp),
                ty: None,
                init: Some(Expr::Literal(Literal::Int(99))),
                span: sp,
            }],
            expr: None,
            span: sp,
        });
        let outer = Expr::Block(Block {
            stmts: vec![
                Stmt::Let {
                    pat: Pattern::Ident("x".into(), true, sp),
                    ty: None,
                    init: Some(Expr::Literal(Literal::Int(1))),
                    span: sp,
                },
                Stmt::Expr(inner),
                Stmt::Assign {
                    target: Expr::Ident("x".into(), sp),
                    expr: Expr::Literal(Literal::Int(2)),
                    span: sp,
                },
            ],
            expr: Some(Box::new(Expr::Ident("x".into(), sp))),
            span: sp,
        });
        assert_eq!(eval_expr(&outer, &ctx), ConstValue::Int(2));
    }

    #[test]
    fn test_v01060_eval_cast_primitives_and_edges() {
        use crate::ast::Type;
        let ctx = std::collections::HashMap::new();
        let cast = |e: Expr, ty: Type| eval_expr(&Expr::Cast(Box::new(e), ty), &ctx);

        assert_eq!(
            cast(Expr::Literal(Literal::Int(259)), Type::Prim("u8".into())),
            ConstValue::Int(3)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(-1)), Type::Prim("u8".into())),
            ConstValue::Int(255)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(200)), Type::Prim("i8".into())),
            ConstValue::Int(-56)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(42)), Type::Prim("i16".into())),
            ConstValue::Int(42)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(42)), Type::Prim("int".into())),
            ConstValue::Int(42)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(42)), Type::Prim("i64".into())),
            ConstValue::Int(42)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(42)), Type::Prim("i128".into())),
            ConstValue::Int(42)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(42)), Type::Prim("u16".into())),
            ConstValue::Int(42)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(65)), Type::Prim("char".into())),
            ConstValue::Int(65)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(42)), Type::Prim("u64".into())),
            ConstValue::Int(42)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(42)), Type::Prim("u128".into())),
            ConstValue::Int(42)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Int(7)),
                Type::Path(vec!["u8".into()], vec![])
            ),
            ConstValue::Int(7)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Int(7)),
                Type::Path(vec!["Custom".into()], vec![])
            ),
            ConstValue::Unknown
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Int(7)),
                Type::Path(vec!["a".into(), "b".into()], vec![]),
            ),
            ConstValue::Unknown
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Int(7)),
                Type::Path(
                    vec!["u8".into()],
                    vec![crate::ast::GenericArg::Type(Type::Prim("int".into()))],
                ),
            ),
            ConstValue::Unknown
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(7)), Type::Error),
            ConstValue::Unknown
        );

        assert_eq!(
            cast(Expr::Literal(Literal::Int(0)), Type::Prim("bool".into())),
            ConstValue::Bool(false)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Int(0x100)),
                Type::Prim("bool".into())
            ),
            ConstValue::Bool(true)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(5)), Type::Prim("f32".into())),
            ConstValue::Float(5.0)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Int(5)), Type::Prim("f64".into())),
            ConstValue::Float(5.0)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Int(i128::MAX)),
                Type::Prim("f32".into())
            ),
            ConstValue::Float((i128::MAX as f32) as f64)
        );

        assert_eq!(
            cast(Expr::Literal(Literal::Float(3.9)), Type::Prim("int".into())),
            ConstValue::Int(3)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Float(f64::NAN)),
                Type::Prim("int".into())
            ),
            ConstValue::Unknown
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Float(1.5)), Type::Prim("f32".into())),
            ConstValue::Float(1.5)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Float(1.5)), Type::Prim("f64".into())),
            ConstValue::Float(1.5)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Float(1e300)),
                Type::Prim("f32".into())
            ),
            ConstValue::Unknown
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Float(f64::INFINITY)),
                Type::Prim("f64".into())
            ),
            ConstValue::Unknown
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Float(-0.0)),
                Type::Prim("bool".into())
            ),
            ConstValue::Bool(false)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Float(f64::NAN)),
                Type::Prim("bool".into())
            ),
            ConstValue::Bool(true)
        );

        assert_eq!(
            cast(Expr::Literal(Literal::Bool(true)), Type::Prim("int".into())),
            ConstValue::Int(1)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Bool(false)),
                Type::Prim("f64".into())
            ),
            ConstValue::Float(0.0)
        );
        assert_eq!(
            cast(Expr::Literal(Literal::Bool(true)), Type::Prim("f64".into())),
            ConstValue::Float(1.0)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Bool(true)),
                Type::Prim("bool".into())
            ),
            ConstValue::Bool(true)
        );
        assert_eq!(
            cast(
                Expr::Literal(Literal::Str("hi".into())),
                Type::Prim("int".into())
            ),
            ConstValue::Unknown
        );
    }

    #[test]
    fn test_v01070_eval_single_segment_path() {
        use crate::ast::{GenericArg, Type};
        let mut ctx = std::collections::HashMap::new();
        ctx.insert("LIMIT".to_string(), ConstValue::Int(64));
        assert_eq!(
            eval_expr(&Expr::Path(vec!["LIMIT".into()], vec![]), &ctx),
            ConstValue::Int(64)
        );
        assert_eq!(
            eval_expr(&Expr::Path(vec!["MISSING".into()], vec![]), &ctx),
            ConstValue::Unknown
        );
        assert_eq!(
            eval_expr(&Expr::Path(vec!["a".into(), "LIMIT".into()], vec![]), &ctx),
            ConstValue::Unknown
        );
        assert_eq!(
            eval_expr(
                &Expr::Path(
                    vec!["LIMIT".into()],
                    vec![GenericArg::Type(Type::Prim("int".into()))]
                ),
                &ctx
            ),
            ConstValue::Unknown
        );
    }
}
