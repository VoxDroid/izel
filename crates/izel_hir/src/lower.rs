use crate::*;
use izel_parser::ast;
use izel_typeck::type_system::Type;

pub struct HirLowerer<'a> {
    pub resolver: &'a izel_resolve::Resolver,
    pub def_types: &'a rustc_hash::FxHashMap<izel_resolve::DefId, Type>,
}

impl<'a> HirLowerer<'a> {
    pub fn new(
        resolver: &'a izel_resolve::Resolver,
        def_types: &'a rustc_hash::FxHashMap<izel_resolve::DefId, Type>,
    ) -> Self {
        Self {
            resolver,
            def_types,
        }
    }

    fn get_def_id(&self, span: Span) -> DefId {
        self.resolver
            .def_ids
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&span)
            .cloned()
            .unwrap_or(DefId(0))
    }

    fn get_type(&self, def_id: DefId) -> Type {
        self.def_types.get(&def_id).cloned().unwrap_or(Type::Error)
    }

    fn lower_ast_type(ast_ty: &ast::Type) -> Type {
        use izel_typeck::type_system::PrimType;
        match ast_ty {
            ast::Type::Prim(name) => match name.as_str() {
                "i8" => Type::Prim(PrimType::I8),
                "i16" => Type::Prim(PrimType::I16),
                "i32" | "int" => Type::Prim(PrimType::I32),
                "i64" => Type::Prim(PrimType::I64),
                "i128" => Type::Prim(PrimType::I128),
                "u8" => Type::Prim(PrimType::U8),
                "u16" => Type::Prim(PrimType::U16),
                "u32" => Type::Prim(PrimType::U32),
                "u64" | "usize" => Type::Prim(PrimType::U64),
                "u128" => Type::Prim(PrimType::U128),
                "f32" | "float" => Type::Prim(PrimType::F32),
                "f64" => Type::Prim(PrimType::F64),
                "bool" => Type::Prim(PrimType::Bool),
                "str" => Type::Prim(PrimType::Str),
                "void" => Type::Prim(PrimType::Void),
                "never" => Type::Prim(PrimType::Never),
                _ => Type::Error,
            },
            ast::Type::Path(segments, _) if segments.len() == 1 => {
                Self::lower_ast_type(&ast::Type::Prim(segments[0].clone()))
            }
            ast::Type::Pointer(inner, is_mut) => Type::Pointer(
                Box::new(Self::lower_ast_type(inner)),
                *is_mut,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
            ast::Type::Optional(inner) => Type::Optional(Box::new(Self::lower_ast_type(inner))),
            ast::Type::Cascade(inner) => Type::Cascade(Box::new(Self::lower_ast_type(inner))),
            ast::Type::Slice(inner) => Type::Slice(Box::new(Self::lower_ast_type(inner))),
            ast::Type::Function {
                params,
                ret,
                effects,
            } => Type::Function {
                params: params.iter().map(Self::lower_ast_type).collect(),
                ret: Box::new(Self::lower_ast_type(ret)),
                effects: izel_typeck::type_system::EffectSet::Concrete(
                    effects
                        .iter()
                        .map(|e| izel_typeck::type_system::Effect::from_name(e))
                        .collect(),
                ),
            },
            _ => Type::Error,
        }
    }

    pub fn lower_module(&self, module: &ast::Module) -> HirModule {
        let mut items = Vec::new();
        for item in &module.items {
            self.lower_item_to_vec(item, &mut items);
        }
        HirModule { items }
    }

    fn lower_item_to_vec(&self, item: &ast::Item, items: &mut Vec<HirItem>) {
        match item {
            ast::Item::Forge(f) => items.push(HirItem::Forge(Box::new(self.lower_forge(f)))),
            ast::Item::Shape(s) => items.push(HirItem::Shape(self.lower_shape(s))),
            ast::Item::Scroll(s) => items.push(HirItem::Scroll(self.lower_scroll(s))),
            ast::Item::Echo(e) => items.push(HirItem::Echo(self.lower_echo(e))),
            ast::Item::Dual(d) => {
                for inner in &d.items {
                    self.lower_item_to_vec(inner, items);
                }
            }
            ast::Item::Impl(i) => {
                for inner in &i.items {
                    if let ast::Item::Forge(f) = inner {
                        if !forge_uses_member_access(f) {
                            items.push(HirItem::Forge(Box::new(self.lower_forge(f))));
                        }
                    }
                }
            }
            ast::Item::Ward(w) => items.push(HirItem::Ward(self.lower_ward(w))),
            ast::Item::Draw(d) => items.push(HirItem::Draw(self.lower_draw(d))),
            ast::Item::Bridge(b) => {
                let mut bridge_items = Vec::new();
                for inner in &b.items {
                    if let ast::Item::Forge(f) = inner {
                        bridge_items.push(self.lower_forge(f));
                    }
                }
                items.push(HirItem::Bridge(HirBridge {
                    abi: b.abi.clone(),
                    items: bridge_items,
                    span: b.span,
                }));
            }
            _ => {}
        }
    }

    fn lower_shape(&self, shape: &ast::Shape) -> HirShape {
        HirShape {
            name: shape.name.clone(),
            def_id: self.get_def_id(shape.span),
            fields: shape.fields.iter().map(|f| f.name.clone()).collect(),
            field_types: shape
                .fields
                .iter()
                .map(|f| (f.name.clone(), Self::lower_ast_type(&f.ty)))
                .collect(),
            span: shape.span,
        }
    }

    fn lower_scroll(&self, scroll: &ast::Scroll) -> HirScroll {
        HirScroll {
            name: scroll.name.clone(),
            def_id: self.get_def_id(scroll.span),
            variants: scroll
                .variants
                .iter()
                .map(|v| HirVariant {
                    name: v.name.clone(),
                    fields: v
                        .fields
                        .as_deref()
                        .unwrap_or(&[])
                        .iter()
                        .map(|f| (f.name.clone(), Self::lower_ast_type(&f.ty)))
                        .collect(),
                    span: v.span,
                })
                .collect(),
            span: scroll.span,
        }
    }

    fn lower_echo(&self, echo: &ast::Echo) -> HirEcho {
        HirEcho {
            body: self.lower_block(&echo.body),
            span: echo.span,
        }
    }

    fn lower_ward(&self, ward: &ast::Ward) -> HirWard {
        let mut items = Vec::new();
        for item in &ward.items {
            self.lower_item_to_vec(item, &mut items);
        }
        HirWard {
            name: ward.name.clone(),
            items,
            span: ward.span,
        }
    }

    fn lower_draw(&self, draw: &ast::Draw) -> HirDraw {
        HirDraw {
            path: draw.path.clone(),
            def_id: None,
            is_wildcard: draw.is_wildcard,
            span: draw.span,
        }
    }

    fn lower_forge(&self, forge: &ast::Forge) -> HirForge {
        let forge_def_id = self.get_def_id(forge.name_span);
        let full_ty = self.get_type(forge_def_id);
        let ret_type = match full_ty {
            Type::Function { ret, .. } => *ret,
            _ => Type::Error,
        };
        HirForge {
            name: forge.name.clone(),
            name_span: forge.name_span,
            def_id: forge_def_id,
            params: forge.params.iter().map(|p| self.lower_param(p)).collect(),
            ret_type,
            attributes: forge.attributes.clone(),
            body: forge.body.as_ref().map(|b| self.lower_block(b)),
            requires: forge.requires.iter().map(|e| self.lower_expr(e)).collect(),
            ensures: forge.ensures.iter().map(|e| self.lower_expr(e)).collect(),
            span: forge.span,
        }
    }

    fn lower_param(&self, param: &ast::Param) -> HirParam {
        let def_id = self.get_def_id(param.span);
        let ty = self.get_type(def_id);
        HirParam {
            name: param.name.clone(),
            def_id,
            ty,
            default_value: param.default_value.as_ref().map(|e| self.lower_expr(e)),
            is_variadic: param.is_variadic,
            span: param.span,
        }
    }

    fn lower_block(&self, block: &ast::Block) -> HirBlock {
        HirBlock {
            stmts: block.stmts.iter().map(|s| self.lower_stmt(s)).collect(),
            expr: block.expr.as_ref().map(|e| Box::new(self.lower_expr(e))),
            span: block.span,
        }
    }

    fn lower_stmt(&self, stmt: &ast::Stmt) -> HirStmt {
        match stmt {
            ast::Stmt::Let {
                pat,
                ty: explicit_ty,
                init,
                span,
                ..
            } => {
                let (name, name_span) = match pat {
                    ast::Pattern::Ident(name, _, span) => (name.clone(), *span),
                    _ => ("_hir_pattern_unsupported".to_string(), *span),
                };
                let def_id = self.get_def_id(name_span);

                let mut ty = self.get_type(def_id);
                if matches!(ty, Type::Error) {
                    if let Some(ast_ty) = explicit_ty {
                        ty = Self::lower_ast_type(ast_ty);
                    }
                }

                HirStmt::Let {
                    name,
                    def_id,
                    ty,
                    init: init.as_ref().map(|e| self.lower_expr(e)),
                    span: *span,
                }
            }
            ast::Stmt::Assign { target, expr, span } => {
                if let ast::Expr::Ident(_, ident_span) = target {
                    HirStmt::Assign {
                        def_id: self.get_def_id(*ident_span),
                        expr: self.lower_expr(expr),
                        span: *span,
                    }
                } else {
                    HirStmt::AssignTarget {
                        target: self.lower_expr(target),
                        expr: self.lower_expr(expr),
                        span: *span,
                    }
                }
            }
            ast::Stmt::Expr(e) => HirStmt::Expr(self.lower_expr(e)),
        }
    }

    fn lower_expr(&self, expr: &ast::Expr) -> HirExpr {
        match expr {
            ast::Expr::Literal(lit) => HirExpr::Literal(lit.clone()),
            ast::Expr::Ident(name, span) => {
                let def_id = self.get_def_id(*span);
                HirExpr::Ident(name.clone(), def_id, self.get_type(def_id), *span)
            }
            ast::Expr::Binary(op, left, right) => HirExpr::Binary(
                op.clone(),
                Box::new(self.lower_expr(left)),
                Box::new(self.lower_expr(right)),
                Type::Error,
            ),
            ast::Expr::Unary(op, inner) => {
                let ty = match op {
                    ast::UnaryOp::Not => Type::Prim(izel_typeck::type_system::PrimType::Bool),
                    _ => Type::Error,
                };
                HirExpr::Unary(op.clone(), Box::new(self.lower_expr(inner)), ty)
            }
            ast::Expr::Call(callee, args) => {
                if let ast::Expr::Member(receiver, method, span) = &**callee {
                    let def_id = self.get_def_id(*span);
                    let method_ty = self.get_type(def_id);
                    let ret_type = if let Type::Function { ret, .. } = &method_ty {
                        (**ret).clone()
                    } else {
                        Type::Error
                    };
                    let mut all_args = Vec::with_capacity(args.len() + 1);
                    let mut receiver_hir = self.lower_expr(receiver);
                    let receiver_is_ptr = matches!(
                        &receiver_hir,
                        HirExpr::Ident(_, _, Type::Pointer(..), _)
                            | HirExpr::Unary(ast::UnaryOp::Ref(_), _, _)
                    );
                    let should_borrow_receiver = match &method_ty {
                        Type::Function { params, .. } => {
                            !receiver_is_ptr && matches!(params.first(), Some(Type::Pointer(..)))
                        }
                        Type::Error => {
                            let is_zone_alloc = matches!(
                                &**receiver,
                                ast::Expr::Ident(name, _) if name == "zone" && method == "allocator"
                            );
                            !is_zone_alloc
                                && matches!(
                                    &receiver_hir,
                                    HirExpr::Ident(_, _, ty, _) if !matches!(ty, Type::Pointer(..))
                                )
                        }
                        _ => false,
                    };
                    if should_borrow_receiver {
                        let is_mut = matches!(
                            &method_ty,
                            Type::Function { params, .. }
                                if matches!(params.first(), Some(Type::Pointer(_, true, _)))
                        );
                        let inner_ty = match &receiver_hir {
                            HirExpr::Ident(_, _, ty, _) => ty.clone(),
                            _ => Type::Error,
                        };
                        receiver_hir = HirExpr::Unary(
                            ast::UnaryOp::Ref(is_mut),
                            Box::new(receiver_hir),
                            Type::Pointer(
                                Box::new(inner_ty),
                                is_mut,
                                izel_typeck::type_system::Lifetime::Anonymous(0),
                            ),
                        );
                    }
                    all_args.push(receiver_hir);
                    all_args.extend(args.iter().map(|a| self.lower_expr(&a.value)));
                    HirExpr::Call(
                        Box::new(HirExpr::Ident(method.clone(), def_id, method_ty, *span)),
                        all_args,
                        vec![],
                        ret_type,
                    )
                } else {
                    let callee_hir = self.lower_expr(callee);
                    let mut ret_type = Type::Error;
                    if let HirExpr::Ident(_, def_id, _, _) = &callee_hir {
                        if let Type::Function { ret, .. } = self.get_type(*def_id) {
                            ret_type = (*ret).clone();
                        }
                    }
                    HirExpr::Call(
                        Box::new(callee_hir),
                        args.iter().map(|a| self.lower_expr(&a.value)).collect(),
                        vec![],
                        ret_type,
                    )
                }
            }
            ast::Expr::Path(segments, _) => {
                let name = if segments.is_empty() {
                    "unknown".to_string()
                } else {
                    segments.join("::")
                };
                HirExpr::Ident(name, DefId(0), Type::Error, Span::dummy())
            }
            ast::Expr::Index(base, idx) => HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "index".to_string(),
                    DefId(0),
                    Type::Error,
                    Span::dummy(),
                )),
                vec![self.lower_expr(base), self.lower_expr(idx)],
                vec![],
                Type::Error,
            ),
            ast::Expr::Member(inner, name, span) => {
                let def_id = self.get_def_id(*span);
                let mut inner_hir = self.lower_expr(inner);
                if let HirExpr::Ident(_, _, ty, _) = &inner_hir {
                    if !matches!(ty, Type::Pointer(..)) {
                        let inner_ty = ty.clone();
                        inner_hir = HirExpr::Unary(
                            ast::UnaryOp::Ref(false),
                            Box::new(inner_hir),
                            Type::Pointer(
                                Box::new(inner_ty),
                                false,
                                izel_typeck::type_system::Lifetime::Anonymous(0),
                            ),
                        );
                    }
                }
                HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        name.clone(),
                        def_id,
                        self.get_type(def_id),
                        *span,
                    )),
                    vec![inner_hir],
                    vec![],
                    Type::Error, // Member access return type handled by typeck later or can be looked up
                )
            }
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => HirExpr::Given {
                cond: Box::new(self.lower_expr(cond)),
                then_block: self.lower_block(then_block),
                else_expr: else_expr.as_ref().map(|e| Box::new(self.lower_expr(e))),
                ty: Type::Error,
            },
            ast::Expr::While { cond, body } => HirExpr::While {
                cond: Box::new(self.lower_expr(cond)),
                body: self.lower_block(body),
            },
            ast::Expr::Loop(body) => HirExpr::Loop {
                body: self.lower_block(body),
            },
            ast::Expr::Each { var, iter, body } => HirExpr::Each {
                var: var.clone(),
                iter: Box::new(self.lower_expr(iter)),
                body: self.lower_block(body),
            },
            ast::Expr::Break => HirExpr::Break,
            ast::Expr::Next => HirExpr::Next,
            ast::Expr::Return(e) => HirExpr::Return(Some(Box::new(self.lower_expr(e)))),
            ast::Expr::Zone { name, body } => HirExpr::Zone {
                name: name.clone(),
                body: self.lower_block(body),
                ty: Type::Error,
            },
            ast::Expr::StructLiteral { path, fields } => {
                let ctor_name = match path {
                    ast::Type::Prim(name) => name.clone(),
                    ast::Type::Path(segments, _) => segments
                        .last()
                        .cloned()
                        .unwrap_or_else(|| "<anon>".to_string()),
                    ast::Type::SelfType => "Self".to_string(),
                    _ => "<anon>".to_string(),
                };

                let args = fields
                    .iter()
                    .map(|(_, expr)| self.lower_expr(expr))
                    .collect::<Vec<_>>();

                HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        ctor_name,
                        DefId(0),
                        Type::Error,
                        Span::dummy(),
                    )),
                    args,
                    vec![],
                    Type::Error,
                )
            }
            ast::Expr::Block(block) => HirExpr::Block {
                block: self.lower_block(block),
                ty: Type::Error,
            },
            ast::Expr::Branch { target, arms } => {
                let lowered_arms = arms
                    .iter()
                    .map(|arm| {
                        let mut bindings = Vec::new();
                        self.collect_pattern_bindings(&arm.pattern, &mut bindings);
                        HirArm {
                            pattern: arm.pattern.clone(),
                            bindings,
                            guard: arm.guard.as_ref().map(|g| self.lower_expr(g)),
                            body: self.lower_expr(&arm.body),
                        }
                    })
                    .collect();
                HirExpr::Branch {
                    target: Box::new(self.lower_expr(target)),
                    arms: lowered_arms,
                    ty: Type::Error,
                }
            }
            ast::Expr::Raw(inner) => HirExpr::Raw(Box::new(self.lower_expr(inner)), Type::Error),
            ast::Expr::Bind { params, body } => HirExpr::Bind {
                params: params.clone(),
                body: Box::new(self.lower_expr(body)),
                ty: Type::Error,
            },
            ast::Expr::Cascade { expr, context } => HirExpr::Cascade {
                expr: Box::new(self.lower_expr(expr)),
                context: context.as_ref().map(|c| Box::new(self.lower_expr(c))),
                ty: Type::Error,
            },
            ast::Expr::Seek {
                body,
                catch_var,
                catch_body,
            } => HirExpr::Seek {
                body: self.lower_block(body),
                catch_var: catch_var.clone(),
                catch_body: catch_body.as_ref().map(|cb| self.lower_block(cb)),
                ty: Type::Error,
            },
            ast::Expr::Tide(inner) => HirExpr::Tide(Box::new(self.lower_expr(inner)), Type::Error),
            ast::Expr::Cast(inner, ty) => {
                HirExpr::Cast(Box::new(self.lower_expr(inner)), Self::lower_ast_type(ty))
            }
            ast::Expr::WitnessNew(arg) => HirExpr::WitnessNew((**arg).clone(), Type::Error),
            ast::Expr::Array(elems) => HirExpr::Array(
                elems.iter().map(|e| self.lower_expr(e)).collect(),
                Type::Error,
            ),
            ast::Expr::ArrayRepeat(val, count) => HirExpr::ArrayRepeat(
                Box::new(self.lower_expr(val)),
                Box::new(self.lower_expr(count)),
                Type::Error,
            ),
        }
    }

    fn collect_pattern_bindings(&self, pat: &ast::Pattern, out: &mut Vec<(String, DefId, Type)>) {
        match pat {
            ast::Pattern::Ident(name, _, span) => {
                let def_id = self.get_def_id(*span);
                out.push((name.clone(), def_id, self.get_type(def_id)));
            }
            ast::Pattern::Variant(_, subpats)
            | ast::Pattern::Tuple(subpats)
            | ast::Pattern::Slice(subpats)
            | ast::Pattern::Or(subpats) => {
                for p in subpats {
                    self.collect_pattern_bindings(p, out);
                }
            }
            ast::Pattern::Struct { fields, .. } => {
                for (_, p) in fields {
                    self.collect_pattern_bindings(p, out);
                }
            }
            ast::Pattern::Literal(_) | ast::Pattern::Rest(_) | ast::Pattern::Wildcard => {}
        }
    }
}

fn forge_uses_member_access(f: &ast::Forge) -> bool {
    f.body.as_ref().is_some_and(block_uses_member_access)
}

fn block_uses_member_access(b: &ast::Block) -> bool {
    b.stmts.iter().any(|stmt| match stmt {
        ast::Stmt::Let { init, .. } => init.as_ref().is_some_and(expr_uses_member_access),
        ast::Stmt::Assign { target, expr, .. } => {
            expr_uses_member_access(target) || expr_uses_member_access(expr)
        }
        ast::Stmt::Expr(e) => expr_uses_member_access(e),
    }) || b.expr.as_deref().is_some_and(expr_uses_member_access)
}

fn expr_uses_member_access(e: &ast::Expr) -> bool {
    match e {
        ast::Expr::Member(_, _, _) => true,
        ast::Expr::Binary(_, l, r) => expr_uses_member_access(l) || expr_uses_member_access(r),
        ast::Expr::Unary(_, inner)
        | ast::Expr::Return(inner)
        | ast::Expr::Raw(inner)
        | ast::Expr::Tide(inner)
        | ast::Expr::Cast(inner, _) => expr_uses_member_access(inner),
        ast::Expr::Call(callee, args) => {
            expr_uses_member_access(callee)
                || args.iter().any(|a| expr_uses_member_access(&a.value))
        }
        ast::Expr::Index(base, idx) => {
            expr_uses_member_access(base) || expr_uses_member_access(idx)
        }
        ast::Expr::Given {
            cond,
            then_block,
            else_expr,
        } => {
            expr_uses_member_access(cond)
                || block_uses_member_access(then_block)
                || else_expr.as_deref().is_some_and(expr_uses_member_access)
        }
        ast::Expr::While { cond, body } => {
            expr_uses_member_access(cond) || block_uses_member_access(body)
        }
        ast::Expr::Loop(body) | ast::Expr::Block(body) | ast::Expr::Zone { body, .. } => {
            block_uses_member_access(body)
        }
        ast::Expr::Each { iter, body, .. } => {
            expr_uses_member_access(iter) || block_uses_member_access(body)
        }
        ast::Expr::Branch { target, arms } => {
            expr_uses_member_access(target)
                || arms.iter().any(|arm| {
                    arm.guard.as_ref().is_some_and(expr_uses_member_access)
                        || expr_uses_member_access(&arm.body)
                })
        }
        ast::Expr::Bind { body, .. } => expr_uses_member_access(body),
        ast::Expr::Cascade { expr, context } => {
            expr_uses_member_access(expr) || context.as_deref().is_some_and(expr_uses_member_access)
        }
        ast::Expr::Seek {
            body, catch_body, ..
        } => {
            block_uses_member_access(body)
                || catch_body.as_ref().is_some_and(block_uses_member_access)
        }
        ast::Expr::StructLiteral { fields, .. } => {
            fields.iter().any(|(_, v)| expr_uses_member_access(v))
        }
        ast::Expr::Literal(_)
        | ast::Expr::Ident(_, _)
        | ast::Expr::Path(_, _)
        | ast::Expr::Break
        | ast::Expr::Next
        | ast::Expr::WitnessNew(_) => false,
        ast::Expr::Array(elems) => elems.iter().any(expr_uses_member_access),
        ast::Expr::ArrayRepeat(val, count) => {
            expr_uses_member_access(val) || expr_uses_member_access(count)
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_resolve::Resolver;
    use izel_span::{BytePos, SourceId};
    use izel_typeck::type_system::{EffectSet, PrimType};
    use rustc_hash::FxHashMap;

    fn sp(n: u32) -> Span {
        Span::new(BytePos(n), BytePos(n + 1), SourceId(0))
    }

    fn ast_prim(name: &str) -> ast::Type {
        ast::Type::Prim(name.to_string())
    }

    #[test]
    fn lower_module_flattens_dual_and_ignores_unsupported_items() {
        let resolver = Resolver::new(None);
        let def_types = FxHashMap::default();

        let shape_span = sp(10);
        let scroll_span = sp(20);
        let forge_name_span = sp(30);

        {
            let mut ids = resolver.def_ids.write().expect("def_ids lock");
            ids.insert(shape_span, DefId(1));
            ids.insert(scroll_span, DefId(2));
            ids.insert(forge_name_span, DefId(3));
        }

        let module = ast::Module {
            items: vec![
                ast::Item::Shape(ast::Shape {
                    name: "S".to_string(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    fields: vec![],
                    attributes: vec![],
                    invariants: vec![],
                    span: shape_span,
                }),
                ast::Item::Dual(ast::Dual {
                    name: "D".to_string(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    items: vec![
                        ast::Item::Scroll(ast::Scroll {
                            name: "E".to_string(),
                            visibility: ast::Visibility::Open,
                            variants: vec![],
                            attributes: vec![],
                            span: scroll_span,
                        }),
                        ast::Item::Alias(ast::Alias {
                            name: "Ignored".to_string(),
                            visibility: ast::Visibility::Open,
                            ty: ast_prim("i32"),
                            attributes: vec![],
                            span: sp(21),
                        }),
                    ],
                    attributes: vec![],
                    span: sp(22),
                }),
                ast::Item::Ward(ast::Ward {
                    name: "W".to_string(),
                    visibility: ast::Visibility::Open,
                    items: vec![ast::Item::Forge(ast::Forge {
                        name: "inside".to_string(),
                        name_span: forge_name_span,
                        visibility: ast::Visibility::Open,
                        is_flow: false,
                        generic_params: vec![],
                        params: vec![],
                        ret_type: ast_prim("i32"),
                        effects: vec![],
                        attributes: vec![],
                        requires: vec![],
                        ensures: vec![],
                        body: Some(ast::Block {
                            stmts: vec![],
                            expr: None,
                            span: sp(31),
                        }),
                        span: sp(32),
                    })],
                    attributes: vec![],
                    span: sp(23),
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string(), "io".to_string()],
                    is_wildcard: true,
                    span: sp(24),
                }),
                ast::Item::Echo(ast::Echo {
                    body: ast::Block {
                        stmts: vec![],
                        expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                        span: sp(25),
                    },
                    attributes: vec![],
                    span: sp(26),
                }),
                ast::Item::Alias(ast::Alias {
                    name: "TopIgnored".to_string(),
                    visibility: ast::Visibility::Open,
                    ty: ast_prim("i32"),
                    attributes: vec![],
                    span: sp(27),
                }),
            ],
        };

        let lowerer = HirLowerer::new(&resolver, &def_types);
        let hir = lowerer.lower_module(&module);

        assert_eq!(hir.items.len(), 5);
        assert!(matches!(hir.items[0], HirItem::Shape(_)));
        assert!(matches!(hir.items[1], HirItem::Scroll(_)));
        assert!(matches!(hir.items[2], HirItem::Ward(_)));
        assert!(matches!(hir.items[3], HirItem::Draw(_)));
        assert!(matches!(hir.items[4], HirItem::Echo(_)));

        assert!(matches!(
            hir.items[2],
            HirItem::Ward(ref ward)
                if ward.items.len() == 1 && matches!(ward.items[0], HirItem::Forge(_))
        ));
    }

    #[test]
    fn lower_forge_reads_type_info_for_return_param_and_calls() {
        let resolver = Resolver::new(None);

        let forge_span = sp(100);
        let param_span = sp(101);
        let local_span = sp(102);
        let callee_span = sp(103);

        {
            let mut ids = resolver.def_ids.write().expect("def_ids lock");
            ids.insert(forge_span, DefId(10));
            ids.insert(param_span, DefId(11));
            ids.insert(local_span, DefId(12));
            ids.insert(callee_span, DefId(13));
        }

        let mut def_types = FxHashMap::default();
        def_types.insert(
            DefId(10),
            Type::Function {
                params: vec![Type::Prim(PrimType::I64)],
                ret: Box::new(Type::Prim(PrimType::Bool)),
                effects: EffectSet::Concrete(vec![]),
            },
        );
        def_types.insert(DefId(11), Type::Prim(PrimType::I64));
        def_types.insert(DefId(12), Type::Prim(PrimType::I32));
        def_types.insert(
            DefId(13),
            Type::Function {
                params: vec![],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![]),
            },
        );

        let forge = ast::Forge {
            name: "f".to_string(),
            name_span: forge_span,
            visibility: ast::Visibility::Open,
            is_flow: false,
            generic_params: vec![],
            params: vec![ast::Param {
                name: "p".to_string(),
                ty: ast_prim("i64"),
                default_value: Some(ast::Expr::Literal(ast::Literal::Int(7))),
                is_variadic: false,
                span: param_span,
            }],
            ret_type: ast_prim("bool"),
            effects: vec![],
            attributes: vec![],
            requires: vec![ast::Expr::Call(
                Box::new(ast::Expr::Ident("callee".to_string(), callee_span)),
                vec![],
            )],
            ensures: vec![ast::Expr::Binary(
                ast::BinaryOp::Eq,
                Box::new(ast::Expr::Ident("x".to_string(), local_span)),
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            )],
            body: Some(ast::Block {
                stmts: vec![ast::Stmt::Let {
                    pat: ast::Pattern::Ident("x".to_string(), false, local_span),
                    ty: None,
                    init: Some(ast::Expr::Literal(ast::Literal::Int(3))),
                    span: sp(104),
                }],
                expr: Some(Box::new(ast::Expr::Ident("x".to_string(), local_span))),
                span: sp(105),
            }),
            span: sp(106),
        };

        let echo = ast::Echo {
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span: sp(107),
            },
            attributes: vec![],
            span: sp(108),
        };
        let module = ast::Module {
            items: vec![ast::Item::Forge(forge), ast::Item::Echo(echo)],
        };
        let lowerer = HirLowerer::new(&resolver, &def_types);
        let hir = lowerer.lower_module(&module);

        let mut checked_forge = false;
        for item in &hir.items {
            if let HirItem::Forge(forge) = item {
                assert_eq!(forge.def_id, DefId(10));
                assert_eq!(forge.ret_type, Type::Prim(PrimType::Bool));
                assert_eq!(forge.params[0].def_id, DefId(11));
                assert_eq!(forge.params[0].ty, Type::Prim(PrimType::I64));
                assert!(forge.params[0].default_value.is_some());

                assert!(matches!(
                    &forge.requires[0],
                    HirExpr::Call(_, _, _, ty) if *ty == Type::Prim(PrimType::I32)
                ));

                let HirBlock { stmts, expr, .. } = forge.body.as_ref().expect("forge body");
                assert_eq!(stmts.len(), 1);
                assert!(expr.is_some());
                checked_forge = true;
            }
        }
        assert!(checked_forge);
    }

    #[test]
    fn lower_stmt_and_expr_cover_special_and_fallback_paths() {
        let resolver = Resolver::new(None);
        let mut def_types = FxHashMap::default();

        let ident_span = sp(200);
        let member_span = sp(201);
        let callee_span = sp(202);

        {
            let mut ids = resolver.def_ids.write().expect("def_ids lock");
            ids.insert(ident_span, DefId(20));
            ids.insert(member_span, DefId(21));
            ids.insert(callee_span, DefId(22));
        }

        def_types.insert(DefId(20), Type::Prim(PrimType::I32));
        def_types.insert(DefId(21), Type::Prim(PrimType::Bool));
        def_types.insert(
            DefId(22),
            Type::Function {
                params: vec![],
                ret: Box::new(Type::Prim(PrimType::I16)),
                effects: EffectSet::Concrete(vec![]),
            },
        );

        let lowerer = HirLowerer::new(&resolver, &def_types);

        let unsupported_let = ast::Stmt::Let {
            pat: ast::Pattern::Wildcard,
            ty: None,
            init: Some(ast::Expr::Literal(ast::Literal::Int(1))),
            span: sp(203),
        };
        let lowered_let = lowerer.lower_stmt(&unsupported_let);
        assert!(matches!(
            lowered_let,
            HirStmt::Let {
                ref name,
                def_id,
                ref ty,
                ..
            } if name == "_hir_pattern_unsupported" && def_id == DefId(0) && *ty == Type::Error
        ));

        let expr_stmt = ast::Stmt::Expr(ast::Expr::Unary(
            ast::UnaryOp::Neg,
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        ));
        assert!(matches!(lowerer.lower_stmt(&expr_stmt), HirStmt::Expr(_)));

        let ident = ast::Expr::Ident("x".to_string(), ident_span);
        let lowered_ident = lowerer.lower_expr(&ident);
        assert!(matches!(
            lowered_ident,
            HirExpr::Ident(ref name, def_id, ref ty, _)
                if name == "x" && def_id == DefId(20) && *ty == Type::Prim(PrimType::I32)
        ));

        let call_ident = ast::Expr::Call(
            Box::new(ast::Expr::Ident("callee".to_string(), callee_span)),
            vec![ast::Arg {
                label: None,
                value: ast::Expr::Literal(ast::Literal::Int(9)),
                span: sp(204),
            }],
        );
        let lowered_call_ident = lowerer.lower_expr(&call_ident);
        assert!(matches!(
            lowered_call_ident,
            HirExpr::Call(_, ref args, _, ref ty)
                if args.len() == 1 && *ty == Type::Prim(PrimType::I16)
        ));

        let call_non_ident =
            ast::Expr::Call(Box::new(ast::Expr::Literal(ast::Literal::Int(1))), vec![]);
        let lowered_call_non_ident = lowerer.lower_expr(&call_non_ident);
        assert!(matches!(
            lowered_call_non_ident,
            HirExpr::Call(_, _, _, ref ty) if *ty == Type::Error
        ));

        let member = ast::Expr::Member(
            Box::new(ast::Expr::Ident("obj".to_string(), ident_span)),
            "field".to_string(),
            member_span,
        );
        let lowered_member = lowerer.lower_expr(&member);
        assert!(matches!(
            lowered_member,
            HirExpr::Call(ref callee, ref args, _, ref ty)
                if args.len() == 1
                    && *ty == Type::Error
                    && matches!(
                        callee.as_ref(),
                        HirExpr::Ident(ref name, def_id, ref field_ty, _)
                            if name == "field"
                                && *def_id == DefId(21)
                                && *field_ty == Type::Prim(PrimType::Bool)
                    )
        ));

        let given = ast::Expr::Given {
            cond: Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
            then_block: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                span: sp(205),
            },
            else_expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
        };
        assert!(matches!(lowerer.lower_expr(&given), HirExpr::Given { .. }));

        let while_expr = ast::Expr::While {
            cond: Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span: sp(206),
            },
        };
        assert!(matches!(
            lowerer.lower_expr(&while_expr),
            HirExpr::While { .. }
        ));

        let non_ident_assign = ast::Stmt::Assign {
            target: ast::Expr::Member(
                Box::new(ast::Expr::Ident("x".to_string(), sp(206))),
                "field".to_string(),
                sp(206),
            ),
            expr: ast::Expr::Literal(ast::Literal::Int(4)),
            span: sp(207),
        };
        assert!(matches!(
            lowerer.lower_stmt(&non_ident_assign),
            HirStmt::AssignTarget { .. }
        ));

        let ret_expr = ast::Expr::Return(Box::new(ast::Expr::Literal(ast::Literal::Int(0))));
        assert!(matches!(
            lowerer.lower_expr(&ret_expr),
            HirExpr::Return(Some(_))
        ));

        let zone_expr = ast::Expr::Zone {
            name: "arena".to_string(),
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span: sp(207),
            },
        };
        assert!(matches!(
            lowerer.lower_expr(&zone_expr),
            HirExpr::Zone { .. }
        ));

        let struct_lit = ast::Expr::StructLiteral {
            path: ast_prim("Point"),
            fields: vec![("x".to_string(), ast::Expr::Literal(ast::Literal::Int(1)))],
        };
        assert!(matches!(lowerer.lower_expr(&struct_lit), HirExpr::Call(..)));

        let struct_lit_path = ast::Expr::StructLiteral {
            path: ast::Type::Path(vec!["geom".to_string(), "Point".to_string()], vec![]),
            fields: vec![],
        };
        let lowered_path = lowerer.lower_expr(&struct_lit_path);
        assert!(matches!(
            lowered_path,
            HirExpr::Call(ref callee, ref args, _, ref ty)
                if args.is_empty()
                    && *ty == Type::Error
                    && matches!(
                        callee.as_ref(),
                        HirExpr::Ident(ref name, _, _, _) if name == "Point"
                    )
        ));

        let struct_lit_empty_path = ast::Expr::StructLiteral {
            path: ast::Type::Path(vec![], vec![]),
            fields: vec![],
        };
        let lowered_empty_path = lowerer.lower_expr(&struct_lit_empty_path);
        assert!(matches!(
            lowered_empty_path,
            HirExpr::Call(ref callee, _, _, _)
                if matches!(
                    callee.as_ref(),
                    HirExpr::Ident(ref name, _, _, _) if name == "<anon>"
                )
        ));

        let path_expr = ast::Expr::Path(vec!["zone".to_string(), "allocator".to_string()], vec![]);
        assert!(matches!(
            lowerer.lower_expr(&path_expr),
            HirExpr::Ident(ref name, _, _, _) if name == "zone::allocator"
        ));

        let bind_expr = ast::Expr::Bind {
            params: vec!["x".to_string()],
            body: Box::new(ast::Expr::Literal(ast::Literal::Nil)),
        };
        assert!(matches!(
            lowerer.lower_expr(&bind_expr),
            HirExpr::Bind { ref params, .. } if params == &vec!["x".to_string()]
        ));

        let block_expr = ast::Expr::Block(ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
            span: sp(205),
        });
        assert!(matches!(
            lowerer.lower_expr(&block_expr),
            HirExpr::Block { .. }
        ));

        let branch_expr = ast::Expr::Branch {
            target: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            arms: vec![
                ast::Arm {
                    pattern: ast::Pattern::Variant(
                        "Some".to_string(),
                        vec![ast::Pattern::Ident("n".to_string(), false, sp(206))],
                    ),
                    guard: Some(ast::Expr::Literal(ast::Literal::Bool(true))),
                    body: ast::Expr::Literal(ast::Literal::Int(2)),
                    span: sp(206),
                },
                ast::Arm {
                    pattern: ast::Pattern::Struct {
                        path: ast_prim("Point"),
                        fields: vec![(
                            "x".to_string(),
                            ast::Pattern::Ident("px".to_string(), false, sp(207)),
                        )],
                    },
                    guard: None,
                    body: ast::Expr::Literal(ast::Literal::Int(3)),
                    span: sp(207),
                },
                ast::Arm {
                    pattern: ast::Pattern::Tuple(vec![ast::Pattern::Literal(ast::Literal::Int(0))]),
                    guard: None,
                    body: ast::Expr::Literal(ast::Literal::Int(4)),
                    span: sp(207),
                },
                ast::Arm {
                    pattern: ast::Pattern::Slice(vec![ast::Pattern::Rest("tail".to_string())]),
                    guard: None,
                    body: ast::Expr::Literal(ast::Literal::Int(5)),
                    span: sp(207),
                },
                ast::Arm {
                    pattern: ast::Pattern::Or(vec![ast::Pattern::Wildcard]),
                    guard: None,
                    body: ast::Expr::Literal(ast::Literal::Int(6)),
                    span: sp(207),
                },
            ],
        };
        assert!(matches!(
            lowerer.lower_expr(&branch_expr),
            HirExpr::Branch { ref arms, .. } if arms.len() == 5
        ));

        let raw_expr = ast::Expr::Raw(Box::new(ast::Expr::Literal(ast::Literal::Int(42))));
        assert!(matches!(lowerer.lower_expr(&raw_expr), HirExpr::Raw(..)));

        let cascade_expr = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Literal(ast::Literal::Int(7))),
            context: Some(Box::new(ast::Expr::Literal(ast::Literal::Str(
                "ctx".to_string(),
            )))),
        };
        assert!(matches!(
            lowerer.lower_expr(&cascade_expr),
            HirExpr::Cascade {
                context: Some(_),
                ..
            }
        ));

        let seek_expr = ast::Expr::Seek {
            body: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                span: sp(208),
            },
            catch_var: Some("err".to_string()),
            catch_body: Some(ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(0)))),
                span: sp(209),
            }),
        };
        assert!(matches!(
            lowerer.lower_expr(&seek_expr),
            HirExpr::Seek {
                catch_var: Some(_),
                catch_body: Some(_),
                ..
            }
        ));

        let tide_expr = ast::Expr::Tide(Box::new(ast::Expr::Literal(ast::Literal::Int(9))));
        assert!(matches!(lowerer.lower_expr(&tide_expr), HirExpr::Tide(..)));

        let witness_expr = ast::Expr::WitnessNew(Box::new(ast::GenericArg::Type(ast_prim("i32"))));
        assert!(matches!(
            lowerer.lower_expr(&witness_expr),
            HirExpr::WitnessNew(..)
        ));

        let binary = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        );
        assert!(matches!(lowerer.lower_expr(&binary), HirExpr::Binary(..)));

        let loop_expr = ast::Expr::Loop(ast::Block {
            stmts: vec![
                ast::Stmt::Expr(ast::Expr::Next),
                ast::Stmt::Expr(ast::Expr::Break),
            ],
            expr: None,
            span: sp(208),
        });
        assert!(matches!(
            lowerer.lower_expr(&loop_expr),
            HirExpr::Loop { .. }
        ));
        assert!(matches!(
            lowerer.lower_expr(&ast::Expr::Break),
            HirExpr::Break
        ));
        assert!(matches!(
            lowerer.lower_expr(&ast::Expr::Next),
            HirExpr::Next
        ));

        let each_expr = ast::Expr::Each {
            var: "item".to_string(),
            iter: Box::new(ast::Expr::Literal(ast::Literal::Int(10))),
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span: sp(209),
            },
        };
        assert!(matches!(
            lowerer.lower_expr(&each_expr),
            HirExpr::Each { ref var, .. } if var == "item"
        ));
    }

    #[test]
    fn lower_stmt_and_expr_cover_remaining_hir_branches() {
        let resolver = izel_resolve::Resolver::new(None);
        let mut def_types = rustc_hash::FxHashMap::default();
        let m_mut_span = Span::new(
            izel_span::BytePos(10),
            izel_span::BytePos(15),
            izel_span::SourceId(0),
        );
        let m_lit_span = Span::new(
            izel_span::BytePos(20),
            izel_span::BytePos(25),
            izel_span::SourceId(0),
        );
        let m_nonfn_span = Span::new(
            izel_span::BytePos(30),
            izel_span::BytePos(35),
            izel_span::SourceId(0),
        );
        {
            let mut map = resolver.def_ids.write().unwrap();
            map.insert(m_mut_span, DefId(100));
            map.insert(m_lit_span, DefId(101));
            map.insert(m_nonfn_span, DefId(102));
        }
        def_types.insert(
            DefId(100),
            Type::Function {
                params: vec![Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    true,
                    izel_typeck::type_system::Lifetime::Static,
                )],
                ret: Box::new(Type::Prim(PrimType::I64)),
                effects: izel_typeck::type_system::EffectSet::Concrete(vec![]),
            },
        );
        def_types.insert(
            DefId(101),
            Type::Function {
                params: vec![Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    false,
                    izel_typeck::type_system::Lifetime::Static,
                )],
                ret: Box::new(Type::Prim(PrimType::Bool)),
                effects: izel_typeck::type_system::EffectSet::Concrete(vec![]),
            },
        );
        def_types.insert(DefId(102), Type::Prim(PrimType::I32));

        let lowerer = HirLowerer::new(&resolver, &def_types);
        let stmts = vec![
            ast::Stmt::Let {
                pat: ast::Pattern::Wildcard,
                ty: None,
                init: Some(ast::Expr::Path(vec![], vec![])),
                span: Span::dummy(),
            },
            ast::Stmt::Expr(ast::Expr::Call(
                Box::new(ast::Expr::Member(
                    Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                    "mut_m".to_string(),
                    m_mut_span,
                )),
                vec![],
            )),
            ast::Stmt::Expr(ast::Expr::Call(
                Box::new(ast::Expr::Member(
                    Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                    "lit_m".to_string(),
                    m_lit_span,
                )),
                vec![],
            )),
            ast::Stmt::Expr(ast::Expr::Call(
                Box::new(ast::Expr::Member(
                    Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                    "nonfn_m".to_string(),
                    m_nonfn_span,
                )),
                vec![],
            )),
        ];
        let body = ast::Block {
            stmts,
            expr: None,
            span: Span::dummy(),
        };
        let forge = ast::Forge {
            name: "f".to_string(),
            name_span: Span::dummy(),
            visibility: ast::Visibility::Open,
            is_flow: false,
            generic_params: vec![],
            params: vec![],
            ret_type: ast::Type::Prim("void".to_string()),
            effects: vec![],
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: Some(body),
            span: Span::dummy(),
        };
        let module = ast::Module {
            items: vec![ast::Item::Forge(forge)],
        };
        let hir = lowerer.lower_module(&module);
        assert_eq!(hir.items.len(), 1);

        let idx_hir = lowerer.lower_expr(&ast::Expr::Index(
            Box::new(ast::Expr::Ident("arr".to_string(), Span::dummy())),
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
        ));
        assert!(matches!(idx_hir, HirExpr::Call(_, _, _, _)));

        let ptr_span = sp(900);
        lowerer
            .resolver
            .def_ids
            .write()
            .unwrap()
            .insert(ptr_span, DefId(88));
        let mut ptr_def_types = rustc_hash::FxHashMap::default();
        ptr_def_types.insert(
            DefId(88),
            Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
        );
        let ptr_lowerer = HirLowerer::new(lowerer.resolver, &ptr_def_types);
        let ptr_member = ptr_lowerer.lower_expr(&ast::Expr::Member(
            Box::new(ast::Expr::Ident("ptr".to_string(), ptr_span)),
            "x".to_string(),
            Span::dummy(),
        ));
        assert!(matches!(
            ptr_member,
            HirExpr::Call(_, ref args, _, _) if matches!(args.as_slice(), [HirExpr::Ident(..)])
        ));

        let lit_member = ptr_lowerer.lower_expr(&ast::Expr::Member(
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            "x".to_string(),
            Span::dummy(),
        ));
        assert!(matches!(lit_member, HirExpr::Call(..)));
    }

    #[test]
    fn lower_impl_methods_filters_member_access_expressions() {
        let resolver = Resolver::new(None);
        let def_types = FxHashMap::default();
        let mut ids = resolver.def_ids.write().expect("def_ids lock");
        ids.insert(sp(1), DefId(1));
        ids.insert(sp(2), DefId(2));
        drop(ids);

        let lowerer = HirLowerer::new(&resolver, &def_types);
        let empty_block = ast::Block {
            stmts: vec![],
            expr: None,
            span: sp(0),
        };
        let member_expr = ast::Expr::Member(
            Box::new(ast::Expr::Ident("self".into(), sp(3))),
            "x".into(),
            sp(4),
        );
        let all_exprs = ast::Block {
            stmts: vec![
                ast::Stmt::Let {
                    pat: ast::Pattern::Wildcard,
                    ty: None,
                    init: Some(ast::Expr::Tide(Box::new(ast::Expr::Literal(
                        ast::Literal::Int(1),
                    )))),
                    span: sp(5),
                },
                ast::Stmt::Expr(ast::Expr::Call(
                    Box::new(ast::Expr::Ident("f".into(), sp(6))),
                    vec![ast::Arg {
                        label: None,
                        value: ast::Expr::Index(
                            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
                            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                        ),
                        span: sp(7),
                    }],
                )),
                ast::Stmt::Expr(ast::Expr::Given {
                    cond: Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
                    then_block: empty_block.clone(),
                    else_expr: Some(Box::new(ast::Expr::While {
                        cond: Box::new(ast::Expr::Literal(ast::Literal::Bool(false))),
                        body: empty_block.clone(),
                    })),
                }),
                ast::Stmt::Expr(ast::Expr::Loop(
                    Box::new(empty_block.clone()).as_ref().clone(),
                )),
                ast::Stmt::Expr(ast::Expr::Each {
                    var: "x".into(),
                    iter: Box::new(ast::Expr::Bind {
                        params: vec![],
                        body: Box::new(ast::Expr::Cascade {
                            expr: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                            context: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
                        }),
                    }),
                    body: empty_block.clone(),
                }),
            ],
            expr: Some(Box::new(ast::Expr::Seek {
                body: empty_block,
                catch_var: None,
                catch_body: Some(ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(member_expr)),
                    span: sp(8),
                }),
            })),
            span: sp(9),
        };

        let module = ast::Module {
            items: vec![ast::Item::Impl(ast::Impl {
                target: ast_prim("Node"),
                weave: None,
                items: vec![
                    ast::Item::Forge(ast::Forge {
                        name: "pure_score".into(),
                        name_span: sp(1),
                        visibility: ast::Visibility::Open,
                        is_flow: false,
                        generic_params: vec![],
                        params: vec![],
                        ret_type: ast_prim("i32"),
                        effects: vec![],
                        attributes: vec![],
                        requires: vec![],
                        ensures: vec![],
                        body: Some(ast::Block {
                            stmts: vec![],
                            expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                            span: sp(1),
                        }),
                        span: sp(1),
                    }),
                    ast::Item::Forge(ast::Forge {
                        name: "uses_member".into(),
                        name_span: sp(2),
                        visibility: ast::Visibility::Open,
                        is_flow: false,
                        generic_params: vec![],
                        params: vec![],
                        ret_type: ast_prim("i32"),
                        effects: vec![],
                        attributes: vec![],
                        requires: vec![],
                        ensures: vec![],
                        body: Some(all_exprs),
                        span: sp(2),
                    }),
                ],
                attributes: vec![],
                span: sp(10),
            })],
        };

        let hir = lowerer.lower_module(&module);
        assert_eq!(hir.items.len(), 1);
        assert!(matches!(&hir.items[0], HirItem::Forge(f) if f.name == "pure_score"));
    }

    #[test]
    fn lower_ast_type_matches_typeck_primitives_and_preserves_def_types() {
        use izel_typeck::type_system::PrimType;
        assert_eq!(
            HirLowerer::lower_ast_type(&ast::Type::Prim("float".to_string())),
            Type::Prim(PrimType::F32)
        );
        assert_eq!(
            HirLowerer::lower_ast_type(&ast::Type::Prim("f64".to_string())),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            HirLowerer::lower_ast_type(&ast::Type::Prim("i128".to_string())),
            Type::Prim(PrimType::I128)
        );
        assert_eq!(
            HirLowerer::lower_ast_type(&ast::Type::Prim("u128".to_string())),
            Type::Prim(PrimType::U128)
        );
        assert_eq!(
            HirLowerer::lower_ast_type(&ast::Type::Prim("usize".to_string())),
            Type::Prim(PrimType::U64)
        );
        assert_eq!(
            HirLowerer::lower_ast_type(&ast::Type::Prim("never".to_string())),
            Type::Prim(PrimType::Never)
        );

        let concrete_ptr = Type::Pointer(
            Box::new(Type::Prim(PrimType::I8)),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let stmt = ast::Stmt::Let {
            pat: ast::Pattern::Ident("p".to_string(), false, Span::dummy()),
            ty: Some(ast::Type::Prim("i64".to_string())),
            init: Some(ast::Expr::Literal(ast::Literal::Int(0))),
            span: Span::dummy(),
        };
        let resolver = izel_resolve::Resolver::new(None);
        resolver
            .def_ids
            .write()
            .unwrap()
            .insert(Span::dummy(), DefId(7));
        let mut def_types = FxHashMap::default();
        def_types.insert(DefId(7), concrete_ptr.clone());
        let lowerer_with_res = HirLowerer::new(&resolver, &def_types);
        let hir_stmt = lowerer_with_res.lower_stmt(&stmt);
        match hir_stmt {
            HirStmt::Let { ty, .. } => assert_eq!(ty, concrete_ptr),
            other => panic!("expected HirStmt::Let, got {other:?}"),
        }
    }

    #[test]
    fn lower_let_uses_explicit_type_annotation_when_def_type_missing() {
        let resolver = Resolver::new(None);
        let def_types = FxHashMap::default();
        let lowerer = HirLowerer::new(&resolver, &def_types);

        for (ty_name, expected) in [
            ("i64", PrimType::I64),
            ("u64", PrimType::U64),
            ("f64", PrimType::F64),
            ("bool", PrimType::Bool),
            ("str", PrimType::Str),
        ] {
            let stmt = ast::Stmt::Let {
                pat: ast::Pattern::Ident("v".to_string(), false, sp(400)),
                ty: Some(ast_prim(ty_name)),
                init: Some(ast::Expr::Literal(ast::Literal::Int(0))),
                span: sp(401),
            };
            let lowered = lowerer.lower_stmt(&stmt);
            assert!(matches!(
                lowered,
                HirStmt::Let { ref ty, .. } if *ty == Type::Prim(expected)
            ));
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0292_coverage_tests {
    use super::*;
    use izel_parser::ast;
    use izel_typeck::type_system::{PrimType, Type};

    #[test]
    fn test_v0292_lower_ast_type_all_primitives_and_paths() {
        for (name, expected) in [
            ("i8", Type::Prim(PrimType::I8)),
            ("i16", Type::Prim(PrimType::I16)),
            ("i32", Type::Prim(PrimType::I32)),
            ("int", Type::Prim(PrimType::I32)),
            ("i64", Type::Prim(PrimType::I64)),
            ("u8", Type::Prim(PrimType::U8)),
            ("u16", Type::Prim(PrimType::U16)),
            ("u32", Type::Prim(PrimType::U32)),
            ("u64", Type::Prim(PrimType::U64)),
            ("f32", Type::Prim(PrimType::F32)),
            ("f64", Type::Prim(PrimType::F64)),
            ("bool", Type::Prim(PrimType::Bool)),
            ("str", Type::Prim(PrimType::Str)),
            ("void", Type::Prim(PrimType::Void)),
            ("unknown_prim", Type::Error),
        ] {
            assert_eq!(
                HirLowerer::lower_ast_type(&ast::Type::Prim(name.to_string())),
                expected
            );
            assert_eq!(
                HirLowerer::lower_ast_type(&ast::Type::Path(vec![name.to_string()], vec![])),
                expected
            );
        }
        assert_eq!(
            HirLowerer::lower_ast_type(&ast::Type::Path(vec!["a".into(), "b".into()], vec![])),
            Type::Error
        );
    }

    #[test]
    fn test_v0292_hir_lower_assign_not_self_and_member_access() {
        let src = r#"
shape Pt { x: i32 }
forge f(p: Pt) -> bool {
    let ~v = p.x
    v = p.x + 1
    let q = Pt { x: p.x }
    let arr = [p.x]
    let b = !false
    give b
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let mut resolver = izel_resolve::Resolver::new(None);
        resolver.resolve_source_file(&cst, src);
        let ast_mod = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let def_types = rustc_hash::FxHashMap::default();
        let lowerer = HirLowerer::new(&resolver, &def_types);
        let _hir = lowerer.lower_module(&ast_mod);
    }

    #[test]
    fn test_v0292_hir_zone_alloc_self_struct_and_member_access_helpers() {
        let resolver = izel_resolve::Resolver::new(None);
        let def_types = rustc_hash::FxHashMap::default();
        let lowerer = HirLowerer::new(&resolver, &def_types);
        let sp = izel_span::Span::dummy();

        // Method call on `zone.allocator()` with unknown (Type::Error) method_ty -> hits L275-283
        let call_expr = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("zone".into(), sp)),
                "allocator".into(),
                sp,
            )),
            vec![],
        );
        let _ = lowerer.lower_expr(&call_expr);

        // Method call on non-zone receiver with Type::Error -> should_borrow_receiver = true
        let call_other = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("obj".into(), sp)),
                "ping".into(),
                sp,
            )),
            vec![],
        );
        let _ = lowerer.lower_expr(&call_other);

        // StructLiteral with SelfType and Error type -> hits L416-417
        let sl_self = ast::Expr::StructLiteral {
            path: ast::Type::SelfType,
            fields: vec![("x".into(), ast::Expr::Literal(ast::Literal::Int(1)))],
        };
        let _ = lowerer.lower_expr(&sl_self);
        let sl_err = ast::Expr::StructLiteral {
            path: ast::Type::Error,
            fields: vec![],
        };
        let _ = lowerer.lower_expr(&sl_err);

        // expr_uses_member_access / block_uses_member_access on Assign, Binary, Branch, StructLiteral
        let mem = ast::Expr::Member(Box::new(ast::Expr::Ident("a".into(), sp)), "b".into(), sp);
        assert!(block_uses_member_access(&ast::Block {
            stmts: vec![ast::Stmt::Assign {
                target: ast::Expr::Ident("x".into(), sp),
                expr: mem.clone(),
                span: sp,
            }],
            expr: None,
            span: sp,
        }));
        assert!(expr_uses_member_access(&ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(mem.clone()),
        )));
        assert!(expr_uses_member_access(&ast::Expr::Branch {
            target: Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
            arms: vec![ast::Arm {
                pattern: ast::Pattern::Wildcard,
                guard: Some(mem.clone()),
                body: ast::Expr::Literal(ast::Literal::Int(1)),
                span: sp,
            }],
        }));
        assert!(expr_uses_member_access(&ast::Expr::StructLiteral {
            path: ast::Type::SelfType,
            fields: vec![("f".into(), mem.clone())],
        }));

        // Exercise all short-circuit true branches of expr_uses_member_access / block_uses_member_access
        let lit = ast::Expr::Literal(ast::Literal::Int(1));
        let mem_blk = ast::Block {
            stmts: vec![],
            expr: Some(Box::new(mem.clone())),
            span: sp,
        };
        let empty_blk = ast::Block {
            stmts: vec![],
            expr: None,
            span: sp,
        };
        assert!(block_uses_member_access(&ast::Block {
            stmts: vec![ast::Stmt::Assign {
                target: mem.clone(),
                expr: lit.clone(),
                span: sp,
            }],
            expr: None,
            span: sp,
        }));
        assert!(expr_uses_member_access(&ast::Expr::Call(
            Box::new(mem.clone()),
            vec![],
        )));
        assert!(expr_uses_member_access(&ast::Expr::Index(
            Box::new(mem.clone()),
            Box::new(lit.clone()),
        )));
        assert!(expr_uses_member_access(&ast::Expr::Given {
            cond: Box::new(lit.clone()),
            then_block: mem_blk.clone(),
            else_expr: None,
        }));
        assert!(expr_uses_member_access(&ast::Expr::While {
            cond: Box::new(mem.clone()),
            body: empty_blk.clone(),
        }));
        assert!(expr_uses_member_access(&ast::Expr::Each {
            var: "i".into(),
            iter: Box::new(mem.clone()),
            body: empty_blk.clone(),
        }));
        assert!(expr_uses_member_access(&ast::Expr::Branch {
            target: Box::new(mem.clone()),
            arms: vec![],
        }));
        assert!(expr_uses_member_access(&ast::Expr::Cascade {
            expr: Box::new(mem.clone()),
            context: None,
        }));
        assert!(expr_uses_member_access(&ast::Expr::Seek {
            body: mem_blk,
            catch_var: None,
            catch_body: None,
        }));

        // Exercise method call auto-borrow false branches:
        // 1) zone.other() (name == "zone" && method != "allocator")
        // 2) receiver is already a pointer calling a Function method and a Type::Error method
        let call_zone_other = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("zone".into(), sp)),
                "other".into(),
                sp,
            )),
            vec![],
        );
        let _ = lowerer.lower_expr(&call_zone_other);

        let ptr_src = r#"
shape Boxed { v: i64 }
impl Boxed {
    forge get(self: *Boxed) -> i64 { give 0; }
}
forge use_ptr(p: *Boxed) -> i64 {
    let a = p.get();
    let b = p.missing_method();
    give a;
}
"#;
        let mut lex = izel_lexer::Lexer::new(ptr_src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, ptr_src.to_string()).parse_source_file();
        let mut res2 = izel_resolve::Resolver::new(None);
        res2.resolve_source_file(&cst, ptr_src);
        let ast2 = izel_ast_lower::Lowerer::new(ptr_src).lower_module(&cst);
        let mut tc2 = izel_typeck::TypeChecker::new();
        tc2.check_ast(&ast2);
        let lowerer2 = HirLowerer::new(&res2, &tc2.def_types);
        let _ = lowerer2.lower_module(&ast2);

        // Directly test L272 (!receiver_is_ptr == false) and L282 (Ident with Type::Pointer)
        let sp_ptr = izel_span::Span::new(
            izel_span::BytePos(10),
            izel_span::BytePos(11),
            izel_span::SourceId(0),
        );
        let sp_meth = izel_span::Span::new(
            izel_span::BytePos(12),
            izel_span::BytePos(15),
            izel_span::SourceId(0),
        );
        let sp_err_meth = izel_span::Span::new(
            izel_span::BytePos(20),
            izel_span::BytePos(23),
            izel_span::SourceId(0),
        );
        let res_direct = izel_resolve::Resolver::new(None);
        {
            let mut defs = res_direct.def_ids.write().unwrap();
            defs.insert(sp_ptr, izel_resolve::DefId(900));
            defs.insert(sp_meth, izel_resolve::DefId(901));
            defs.insert(sp_err_meth, izel_resolve::DefId(902));
        }
        let mut dt = rustc_hash::FxHashMap::default();
        let ptr_ty = Type::Pointer(
            Box::new(Type::Prim(PrimType::I64)),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        dt.insert(izel_resolve::DefId(900), ptr_ty.clone());
        dt.insert(
            izel_resolve::DefId(901),
            Type::Function {
                params: vec![ptr_ty],
                ret: Box::new(Type::Prim(PrimType::I64)),
                effects: izel_typeck::type_system::EffectSet::Concrete(vec![]),
            },
        );
        dt.insert(izel_resolve::DefId(902), Type::Error);
        let lowerer_direct = HirLowerer::new(&res_direct, &dt);
        let call_ptr_fn = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("p".into(), sp_ptr)),
                "get".into(),
                sp_meth,
            )),
            vec![],
        );
        let _ = lowerer_direct.lower_expr(&call_ptr_fn);
        let call_ptr_err = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("p".into(), sp_ptr)),
                "missing".into(),
                sp_err_meth,
            )),
            vec![],
        );
        let _ = lowerer_direct.lower_expr(&call_ptr_err);

        // Wave 5C: cover remaining hir/lower branches (L85, L308, L319, L528, L545, L561-562)
        // L85 false branch: Impl containing a non-Forge item
        let impl_with_non_forge = ast::Module {
            items: vec![ast::Item::Impl(ast::Impl {
                target: ast::Type::Path(vec!["S".into()], vec![]),
                weave: None,
                items: vec![ast::Item::Draw(ast::Draw {
                    path: vec![],
                    is_wildcard: false,
                    span: sp_ptr,
                })],
                attributes: vec![],
                span: sp_ptr,
            })],
        };
        let _ = lowerer_direct.lower_module(&impl_with_non_forge);

        // L308: method call on pointer with 1 argument
        let call_ptr_with_arg = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("p".into(), sp_ptr)),
                "get".into(),
                sp_meth,
            )),
            vec![ast::Arg {
                label: None,
                value: ast::Expr::Literal(ast::Literal::Int(7)),
                span: sp_ptr,
            }],
        );
        let _ = lowerer_direct.lower_expr(&call_ptr_with_arg);

        // L319 false branch: direct call to Ident whose DefId maps to Type::Error (non-Function)
        let direct_err_call = ast::Expr::Call(
            Box::new(ast::Expr::Ident("missing".into(), sp_err_meth)),
            vec![],
        );
        let _ = lowerer_direct.lower_expr(&direct_err_call);

        // L528, L545, L561-562: expr_uses_member_access true branches on lhs/cond/arm.body
        let mem = ast::Expr::Member(
            Box::new(ast::Expr::Ident("p".into(), sp_ptr)),
            "x".into(),
            sp_meth,
        );
        assert!(expr_uses_member_access(&ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(mem.clone()),
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        )));
        assert!(expr_uses_member_access(&ast::Expr::Given {
            cond: Box::new(mem.clone()),
            then_block: ast::Block {
                stmts: vec![],
                expr: None,
                span: sp_ptr,
            },
            else_expr: None,
        }));
        assert!(expr_uses_member_access(&ast::Expr::Branch {
            target: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            arms: vec![ast::Arm {
                pattern: ast::Pattern::Wildcard,
                guard: None,
                body: mem,
                span: sp_ptr,
            }],
        }));
    }

    #[test]
    fn test_v037_hir_preserves_shape_field_types_and_scroll_variants() {
        let sp = Span::dummy();
        let module = ast::Module {
            items: vec![
                ast::Item::Shape(ast::Shape {
                    name: "Vec2".to_string(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    fields: vec![
                        ast::Field {
                            name: "x".to_string(),
                            visibility: ast::Visibility::Open,
                            ty: ast::Type::Prim("f64".to_string()),
                            span: sp,
                        },
                        ast::Field {
                            name: "y".to_string(),
                            visibility: ast::Visibility::Open,
                            ty: ast::Type::Prim("f64".to_string()),
                            span: sp,
                        },
                    ],
                    attributes: vec![],
                    invariants: vec![],
                    span: sp,
                }),
                ast::Item::Scroll(ast::Scroll {
                    name: "Msg".to_string(),
                    visibility: ast::Visibility::Open,
                    variants: vec![
                        ast::Variant {
                            name: "Ping".to_string(),
                            fields: None,
                            span: sp,
                        },
                        ast::Variant {
                            name: "Data".to_string(),
                            fields: Some(vec![ast::Field {
                                name: "len".to_string(),
                                visibility: ast::Visibility::Open,
                                ty: ast::Type::Prim("i32".to_string()),
                                span: sp,
                            }]),
                            span: sp,
                        },
                    ],
                    attributes: vec![],
                    span: sp,
                }),
            ],
        };
        let resolver = izel_resolve::Resolver::new(None);
        let def_types = rustc_hash::FxHashMap::default();
        let hir = HirLowerer::new(&resolver, &def_types).lower_module(&module);
        match &hir.items[0] {
            HirItem::Shape(s) => {
                assert_eq!(s.field_types.len(), 2);
                assert_eq!(s.field_types[0].0, "x");
            }
            other => panic!("expected HirItem::Shape, got {other:?}"),
        }
        match &hir.items[1] {
            HirItem::Scroll(sc) => {
                assert_eq!(sc.variants.len(), 2);
                assert_eq!(sc.variants[0].name, "Ping");
                assert!(sc.variants[0].fields.is_empty());
                assert_eq!(sc.variants[1].name, "Data");
                assert_eq!(sc.variants[1].fields.len(), 1);
            }
            other => panic!("expected HirItem::Scroll, got {other:?}"),
        }
    }

    #[test]
    fn get_def_id_recovers_from_poisoned_rwlock() {
        let resolver = izel_resolve::Resolver::new(None);
        let span = Span::new(
            izel_span::BytePos(1),
            izel_span::BytePos(5),
            izel_span::SourceId(0),
        );
        resolver.def_ids.write().unwrap().insert(span, DefId(42));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = resolver.def_ids.write().unwrap();
            panic!("poison");
        }));
        let def_types = rustc_hash::FxHashMap::default();
        let lowerer = HirLowerer::new(&resolver, &def_types);
        assert_eq!(lowerer.get_def_id(span), DefId(42));
    }

    #[test]
    fn test_v0600_hir_cast_lowering_and_member_access() {
        let resolver = izel_resolve::Resolver::new(None);
        let def_types = rustc_hash::FxHashMap::default();
        let lowerer = HirLowerer::new(&resolver, &def_types);
        let cast_expr = ast::Expr::Cast(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("p".to_string(), Span::dummy())),
                "x".to_string(),
                Span::dummy(),
            )),
            ast::Type::Prim("i64".to_string()),
        );
        assert!(expr_uses_member_access(&cast_expr));
        let lowered = lowerer.lower_expr(&cast_expr);
        assert!(matches!(
            lowered,
            HirExpr::Cast(_, Type::Prim(PrimType::I64))
        ));
    }

    #[test]
    fn test_v0620_hir_cast_preserves_compound_target_types() {
        let ptr_ty = HirLowerer::lower_ast_type(&ast::Type::Pointer(
            Box::new(ast::Type::Prim("i64".to_string())),
            true,
        ));
        assert!(matches!(
            ptr_ty,
            Type::Pointer(inner, true, _) if *inner == Type::Prim(PrimType::I64)
        ));
        let opt_ty = HirLowerer::lower_ast_type(&ast::Type::Optional(Box::new(ast::Type::Prim(
            "u8".to_string(),
        ))));
        assert!(matches!(
            opt_ty,
            Type::Optional(inner) if *inner == Type::Prim(PrimType::U8)
        ));
        let casc_ty = HirLowerer::lower_ast_type(&ast::Type::Cascade(Box::new(ast::Type::Prim(
            "bool".to_string(),
        ))));
        assert!(matches!(
            casc_ty,
            Type::Cascade(inner) if *inner == Type::Prim(PrimType::Bool)
        ));
        let slice_ty = HirLowerer::lower_ast_type(&ast::Type::Slice(Box::new(ast::Type::Prim(
            "f64".to_string(),
        ))));
        assert!(matches!(
            slice_ty,
            Type::Slice(inner) if *inner == Type::Prim(PrimType::F64)
        ));
        let fn_ty = HirLowerer::lower_ast_type(&ast::Type::Function {
            params: vec![ast::Type::Prim("i64".to_string())],
            ret: Box::new(ast::Type::Prim("bool".to_string())),
            effects: vec![],
        });
        assert!(matches!(
            fn_ty,
            Type::Function { ref params, ref ret, .. }
                if params == &[Type::Prim(PrimType::I64)] && **ret == Type::Prim(PrimType::Bool)
        ));
    }

    #[test]
    fn test_v0640_lower_ast_type_preserves_function_effects() {
        use izel_typeck::type_system::{Effect, EffectSet, PrimType, Type};
        let fn_ty = HirLowerer::lower_ast_type(&ast::Type::Function {
            params: vec![ast::Type::Prim("i32".to_string())],
            ret: Box::new(ast::Type::Prim("void".to_string())),
            effects: vec!["io".to_string(), "custom_eff".to_string()],
        });
        assert!(matches!(
            fn_ty,
            Type::Function {
                ref params,
                ref ret,
                effects: EffectSet::Concrete(ref effs),
            } if params == &[Type::Prim(PrimType::I32)]
                && **ret == Type::Prim(PrimType::Void)
                && effs == &[Effect::IO, Effect::User("custom_eff".to_string())]
        ));
    }

    #[test]
    fn test_v0950_hir_expr_uses_member_access_array() {
        let arr_no = ast::Expr::Array(vec![ast::Expr::Literal(ast::Literal::Int(1))]);
        let arr_yes = ast::Expr::Array(vec![ast::Expr::Member(
            Box::new(ast::Expr::Ident("obj".to_string(), Span::dummy())),
            "field".to_string(),
            Span::dummy(),
        )]);
        assert!(!expr_uses_member_access(&arr_no));
        assert!(expr_uses_member_access(&arr_yes));
    }

    #[test]
    fn test_v0960_hir_lower_array_repeat_and_member_access() {
        let resolver = izel_resolve::Resolver::new(None);
        let def_types = rustc_hash::FxHashMap::default();
        let lowerer = HirLowerer::new(&resolver, &def_types);
        let rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Int(7))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
        );
        let lowered = lowerer.lower_expr(&rep);
        assert!(matches!(lowered, HirExpr::ArrayRepeat(_, _, _)));

        let mem = ast::Expr::Member(
            Box::new(ast::Expr::Ident("obj".to_string(), Span::dummy())),
            "field".to_string(),
            Span::dummy(),
        );
        let lit = ast::Expr::Literal(ast::Literal::Int(1));
        assert!(!expr_uses_member_access(&rep));
        assert!(expr_uses_member_access(&ast::Expr::ArrayRepeat(
            Box::new(mem.clone()),
            Box::new(lit.clone()),
        )));
        assert!(expr_uses_member_access(&ast::Expr::ArrayRepeat(
            Box::new(lit),
            Box::new(mem),
        )));
    }

    #[test]
    fn test_v01170_lower_bridge_keeps_forges_and_ignores_non_forge_items() {
        let sp = Span::dummy();
        let resolver = izel_resolve::Resolver::new(None);
        let def_types = rustc_hash::FxHashMap::default();
        let lowerer = HirLowerer::new(&resolver, &def_types);
        let bridge_ast = ast::Item::Bridge(ast::Bridge {
            abi: Some("C".to_string()),
            items: vec![
                ast::Item::Forge(ast::Forge {
                    name: "abs".to_string(),
                    name_span: sp,
                    visibility: ast::Visibility::Open,
                    is_flow: false,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: ast::Type::Prim("i32".to_string()),
                    effects: vec![],
                    attributes: vec![],
                    requires: vec![],
                    ensures: vec![],
                    body: None,
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
            ],
            attributes: vec![],
            span: sp,
        });
        let module = ast::Module {
            items: vec![bridge_ast],
        };
        let hir = lowerer.lower_module(&module);
        assert_eq!(hir.items.len(), 1);
        match &hir.items[0] {
            HirItem::Bridge(b) => {
                assert_eq!(b.abi.as_deref(), Some("C"));
                assert_eq!(b.items.len(), 1);
                assert_eq!(b.items[0].name, "abs");
            }
            other => panic!("expected HirItem::Bridge, got {:?}", other),
        }
    }
}
