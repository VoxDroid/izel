use crate::*;
use izel_hir::{HirBlock, HirExpr, HirForge, HirStmt};
use izel_parser::ast::{BinaryOp, UnaryOp};
use izel_resolve::DefId;
use izel_typeck::type_system::{PrimType, Type};
use std::collections::HashMap;

enum PatternMatch {
    Always,
    Cond(Operand),
    Never,
    Unsupported,
}

pub struct MirLowerer {
    body: MirBody,
    current_block: BlockId,
    header: BlockId,
    forge_name: String,
    forge_def_id: DefId,
    has_requires: bool,
    param_defs: Vec<DefId>,
    /// Map from DefId to Local slot
    vars: HashMap<DefId, Local>,
    pub check_contracts: bool,
    current_ensures: Vec<HirExpr>,
    loop_stack: Vec<(BlockId, BlockId, usize, usize)>,
    active_zones: Vec<String>,
    active_bind_params: Vec<String>,
    active_each_vars: Vec<(String, Local)>,
    drop_scopes: Vec<Vec<(Local, String)>>,
    local_decl_scope: HashMap<Local, usize>,
    pub drop_hooks: HashMap<DefId, String>,
    last_yielded_drop: Option<(Local, String)>,
}

impl Default for MirLowerer {
    fn default() -> Self {
        Self::new()
    }
}

impl MirLowerer {
    pub fn new() -> Self {
        let body = MirBody::new();
        let entry = body.entry;
        Self {
            body,
            current_block: entry,
            header: entry,
            forge_name: String::new(),
            forge_def_id: DefId(0),
            has_requires: false,
            param_defs: Vec::new(),
            vars: HashMap::new(),
            check_contracts: false,
            current_ensures: Vec::new(),
            loop_stack: Vec::new(),
            active_zones: Vec::new(),
            active_bind_params: Vec::new(),
            active_each_vars: Vec::new(),
            drop_scopes: Vec::new(),
            local_decl_scope: HashMap::new(),
            drop_hooks: HashMap::new(),
            last_yielded_drop: None,
        }
    }

    pub fn register_drop_hook(&mut self, shape_def_id: DefId, drop_fn: String) {
        self.drop_hooks.insert(shape_def_id, drop_fn);
    }

    fn auto_drop_fn_for_call(callee_name: &str) -> Option<&'static str> {
        match callee_name {
            "concat"
            | "slice"
            | "replace"
            | "to_upper"
            | "to_lower"
            | "trim"
            | "str_concat"
            | "str_slice"
            | "str_replace"
            | "str_to_upper"
            | "str_to_lower"
            | "str_trim"
            | "str_repeat"
            | "path_str_slice"
            | "path_str_concat"
            | "to_str"
            | "read_file"
            | "read_stdin"
            | "native_read_file"
            | "vec_new"
            | "vec_reserve"
            | "vec_push_grow"
            | "intmap_new"
            | "map_new"
            | "env_get_or"
            | "net_tcp_read"
            | "https_request"
            | "https_get"
            | "https_post_json"
            | "http_get_url"
            | "str_join2"
            | "fs_read_text"
            | "json_get_str"
            | "json_get_str_or"
            | "json_escape"
            | "json_quote"
            | "json_obj_join"
            | "http_body"
            | "http_query_pair"
            | "json_kv_str"
            | "json_kv_int"
            | "json_kv_bool"
            | "json_obj_wrap"
            | "json_arr_wrap"
            | "net_tcp_read_hex"
            | "net_udp_recv"
            | "net_udp_recv_hex"
            | "http_raw_request"
            | "http_get"
            | "http_get_hex"
            | "http_post"
            | "env_get"
            | "env_cwd"
            | "env_temp_dir"
            | "fs_temp_dir"
            | "args_get"
            | "list_dir"
            | "list_dir_structured"
            | "read_file_bytes_hex"
            | "path_join"
            | "path_basename"
            | "path_dirname"
            | "path_ext"
            | "path_stem" => Some("__izel_auto_free"),
            "zone_new" => Some("zone_free"),
            "strmap_new" | "strmap_put_grow" => Some("strmap_free"),
            _ => None,
        }
    }

    fn consumed_arg_indices(callee_name: &str) -> &'static [usize] {
        match callee_name {
            "free" | "str_free" | "free_str" | "path_free_str" | "vec_free" | "map_free"
            | "intmap_free" | "strmap_free" | "zone_free" | "http_raw_str_free"
            | "http_free_str" | "http_raw_free" | "json_free_str" | "fs_free_str"
            | "fs_raw_free" | "env_free_str" | "args_free_str" | "args_raw_free"
            | "csv_free_str" | "net_free_str" | "net_raw_free" => &[0],
            "write_ptr" | "izel_rt_shape_set" | "strmap_set" | "strmap_put_grow"
            | "vec_push_grow" | "vec_reserve" => &[],
            _ => &[],
        }
    }

    fn untrack_drop(&mut self, local: Local) -> Option<String> {
        for scope in self.drop_scopes.iter_mut().rev() {
            if let Some(pos) = scope.iter().rposition(|(l, _)| *l == local) {
                return Some(scope.remove(pos).1);
            }
        }
        None
    }

    fn intersect_drop_scopes(base: &mut [Vec<(Local, String)>], branch: &[Vec<(Local, String)>]) {
        for (dst, src) in base.iter_mut().zip(branch.iter()) {
            dst.retain(|(l, _)| src.iter().any(|(sl, _)| sl == l));
        }
    }

    fn track_drop(&mut self, local: Local, drop_fn: String) {
        self.untrack_drop(local);
        if self.drop_scopes.is_empty() {
            return;
        }
        let depth = self
            .local_decl_scope
            .get(&local)
            .copied()
            .unwrap_or(self.drop_scopes.len() - 1)
            .min(self.drop_scopes.len() - 1);
        self.drop_scopes[depth].push((local, drop_fn));
    }

    fn emit_drops_from_depth(&mut self, min_depth: usize, skip_local: Option<Local>) {
        if self.body.blocks[self.current_block].terminator.is_some() {
            return;
        }
        let mut to_emit: Vec<(Local, String)> = Vec::new();
        for scope in self.drop_scopes[min_depth..].iter().rev() {
            for (local, drop_fn) in scope.iter().rev() {
                if skip_local != Some(*local) {
                    to_emit.push((*local, drop_fn.clone()));
                }
            }
        }
        for (local, drop_fn) in to_emit {
            let op = self.drop_operand_for(local);
            self.body.blocks[self.current_block]
                .instructions
                .push(Instruction::Call(None, drop_fn, vec![op]));
        }
    }

    fn drop_operand_for(&self, local: Local) -> Operand {
        if self
            .body
            .locals
            .get(local.0)
            .is_some_and(|d| Self::is_type_copyable(&d.ty))
        {
            Operand::Copy(local)
        } else {
            Operand::Move(local)
        }
    }

    fn known_alloc_return_type(callee_name: &str) -> Option<Type> {
        match callee_name {
            "concat" | "slice" | "replace" | "to_upper" | "to_lower" | "trim" | "str_concat"
            | "str_slice" | "str_replace" | "str_to_upper" | "str_to_lower" | "str_trim"
            | "str_repeat" | "path_str_slice" | "path_str_concat" | "to_str" | "read_file"
            | "read_stdin" | "native_read_file" => Some(Type::Prim(PrimType::Str)),
            "vec_new" | "vec_reserve" | "vec_push_grow" | "intmap_new" | "strmap_new"
            | "strmap_put_grow" | "zone_new" => Some(Type::Pointer(
                Box::new(Type::Prim(PrimType::U8)),
                false,
                izel_typeck::type_system::Lifetime::Static,
            )),
            _ => None,
        }
    }

    fn has_pending_drops(&self) -> bool {
        self.drop_scopes.iter().any(|s| !s.is_empty())
    }

    fn emit_zone_exits_from(&mut self, min_depth: usize) {
        if self.body.blocks[self.current_block].terminator.is_some() {
            return;
        }
        let zones: Vec<String> = self.active_zones[min_depth..]
            .iter()
            .rev()
            .cloned()
            .collect();
        for z in zones {
            self.body.blocks[self.current_block]
                .instructions
                .push(Instruction::ZoneExit(z));
        }
    }

    fn emit_scope_drops(&mut self, scope: Vec<(Local, String)>) {
        if self.body.blocks[self.current_block].terminator.is_some() {
            return;
        }
        for (local, drop_fn) in scope.into_iter().rev() {
            let op = self.drop_operand_for(local);
            self.body.blocks[self.current_block]
                .instructions
                .push(Instruction::Call(None, drop_fn, vec![op]));
        }
    }

    fn peek_drop_fn_for_expr(&self, val_expr: &HirExpr) -> Option<String> {
        match val_expr {
            HirExpr::Call(callee, _, _, _) => {
                if let HirExpr::Ident(callee_name, _, _, _) = callee.as_ref() {
                    if let Some(df) = Self::auto_drop_fn_for_call(callee_name) {
                        return Some(df.to_string());
                    }
                }
                None
            }
            HirExpr::Block { block, .. } | HirExpr::Zone { body: block, .. } => block
                .expr
                .as_deref()
                .and_then(|t| self.peek_drop_fn_for_expr(t)),
            HirExpr::Given {
                then_block,
                else_expr: Some(el),
                ..
            } => {
                let then_df = then_block
                    .expr
                    .as_deref()
                    .and_then(|t| self.peek_drop_fn_for_expr(t))?;
                let else_df = self.peek_drop_fn_for_expr(el)?;
                (then_df == else_df).then_some(then_df)
            }
            HirExpr::Branch { arms, .. } => {
                let first = arms.first()?;
                let expected = self.peek_drop_fn_for_expr(&first.body)?;
                arms[1..]
                    .iter()
                    .all(|arm| {
                        self.peek_drop_fn_for_expr(&arm.body).as_deref() == Some(expected.as_str())
                    })
                    .then_some(expected)
            }
            _ => None,
        }
    }

    fn take_yielded_or_peek_drop_fn(&mut self, expr: &HirExpr) -> Option<String> {
        if let Some((_, df)) = self.last_yielded_drop.take() {
            return Some(df);
        }
        self.peek_drop_fn_for_expr(expr)
    }

    fn resolve_drop_fn_for_binding(
        &mut self,
        val_expr: &HirExpr,
        local_ty: &Type,
    ) -> Option<String> {
        let yielded = self.last_yielded_drop.take();
        match val_expr {
            HirExpr::Ident(_, src_def_id, _, _) => {
                if let Some(&src_local) = self.vars.get(src_def_id) {
                    let cur_depth = self.drop_scopes.len().saturating_sub(1);
                    let src_depth = self
                        .local_decl_scope
                        .get(&src_local)
                        .copied()
                        .unwrap_or(cur_depth);
                    if src_depth >= cur_depth {
                        if let Some(df) = self.untrack_drop(src_local) {
                            return Some(df);
                        }
                    }
                }
            }
            HirExpr::Call(callee, _, _, _) => {
                if let HirExpr::Ident(callee_name, _, _, _) = callee.as_ref() {
                    if let Some(df) = Self::auto_drop_fn_for_call(callee_name) {
                        return Some(df.to_string());
                    }
                }
            }
            HirExpr::Block { block, .. } | HirExpr::Zone { body: block, .. } => {
                if let Some((_, df)) = yielded {
                    return Some(df);
                }
                if let Some(tail) = &block.expr {
                    if let Some(df) = self.resolve_drop_fn_for_binding(tail, local_ty) {
                        return Some(df);
                    }
                }
            }
            HirExpr::Given { .. } | HirExpr::Branch { .. } => {
                if let Some((_, df)) = yielded {
                    return Some(df);
                }
            }
            _ => {}
        }
        if let Type::Adt(def_id) = local_ty {
            if let Some(df) = self.drop_hooks.get(def_id) {
                return Some(df.clone());
            }
        }
        None
    }

    pub fn lower_forge(&mut self, forge: &HirForge) -> MirBody {
        self.vars.clear();
        self.loop_stack.clear();
        self.active_zones.clear();
        self.active_each_vars.clear();
        self.drop_scopes.clear();
        self.local_decl_scope.clear();
        self.last_yielded_drop = None;
        self.current_ensures = forge.ensures.clone();
        self.body.arg_count = forge.params.len();
        self.forge_name = forge.name.clone();
        self.forge_def_id = forge.def_id;
        self.has_requires = !forge.requires.is_empty();
        self.param_defs = forge.params.iter().map(|p| p.def_id).collect();

        let entry = self.body.entry;
        let header = self.body.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        });
        self.header = header;

        // Lower parameters as initial definitions in entry
        for param in &forge.params {
            let local = self.new_local(param.name.clone(), param.ty.clone());
            self.write_variable(param.def_id, local);
        }

        self.body
            .blocks
            .add_edge(entry, header, ControlFlow::Unconditional);
        self.body.blocks[entry].terminator = Some(Terminator::Goto(header));
        self.current_block = header;

        if let Some(body) = &forge.body {
            let tail_rv = self.lower_block(body);
            if self.body.blocks[self.current_block].terminator.is_none()
                && body.expr.is_some()
                && !matches!(forge.ret_type, Type::Prim(PrimType::Void | PrimType::None))
            {
                let ret_op = self.rvalue_to_operand(tail_rv);
                self.body.blocks[self.current_block].terminator =
                    Some(Terminator::Return(Some(ret_op)));
            }
        }

        let block = &mut self.body.blocks[self.current_block];
        if block.terminator.is_none() {
            block.terminator = Some(Terminator::Return(None));
        }

        std::mem::take(&mut self.body)
    }

    fn new_local(&mut self, name: String, ty: Type) -> Local {
        let id = self.body.locals.len();
        self.body.locals.push(LocalData { name, ty });
        Local(id)
    }

    fn write_variable(&mut self, var: DefId, local: Local) {
        self.vars.insert(var, local);
    }

    fn is_type_copyable(ty: &Type) -> bool {
        match ty {
            Type::Prim(_) => true,
            Type::Pointer(_, is_mut, _) => !*is_mut,
            Type::Witness(_) | Type::BuiltinWitness(_, _) => true,
            Type::Optional(inner) => Self::is_type_copyable(inner),
            Type::Error => true,
            _ => false,
        }
    }

    fn resolve_ident_local(&mut self, ident_name: &str, var: DefId, ty: &Type) -> Local {
        if !self.vars.contains_key(&var) {
            let mut found_each = None;
            for (n, l) in self.active_each_vars.iter().rev() {
                if n == ident_name {
                    found_each = Some(*l);
                    break;
                }
            }
            if let Some(local) = found_each {
                self.write_variable(var, local);
                return local;
            }
        }
        if !self.vars.contains_key(&var) && self.active_zones.iter().any(|z| z == ident_name) {
            let local_ty = if matches!(ty, Type::Error) {
                Type::Prim(PrimType::ZoneAllocator)
            } else {
                ty.clone()
            };
            let local = self.new_local(ident_name.to_string(), local_ty);
            self.write_variable(var, local);
        } else if !self.vars.contains_key(&var)
            && self.active_bind_params.iter().any(|p| p == ident_name)
        {
            let local = self.new_local(ident_name.to_string(), ty.clone());
            self.write_variable(var, local);
            self.body.blocks[self.current_block]
                .instructions
                .push(Instruction::Assign(
                    local,
                    Rvalue::Use(Operand::Constant(Constant::Int(0))),
                ));
        }
        self.read_variable(var)
    }

    fn read_variable(&mut self, var: DefId) -> Local {
        self.get_var_local(var)
    }

    fn get_var_local(&mut self, var: DefId) -> Local {
        if let Some(&local) = self.vars.get(&var) {
            local
        } else {
            let local = self.new_local(format!("v{:?}", var), Type::Error);
            self.vars.insert(var, local);
            local
        }
    }

    fn expr_span_lo(expr: &HirExpr) -> Option<u32> {
        match expr {
            HirExpr::Ident(_, _, _, span) => Some(span.lo.0),
            HirExpr::Call(callee, ..) => Self::expr_span_lo(callee),
            HirExpr::Binary(_, lhs, rhs, _) => {
                Self::expr_span_lo(lhs).or_else(|| Self::expr_span_lo(rhs))
            }
            HirExpr::Unary(_, inner, _)
            | HirExpr::Raw(inner, _)
            | HirExpr::Tide(inner, _)
            | HirExpr::Cast(inner, _)
            | HirExpr::Cascade { expr: inner, .. } => Self::expr_span_lo(inner),
            HirExpr::Given { cond, .. } | HirExpr::While { cond, .. } => Self::expr_span_lo(cond),
            HirExpr::Branch { target, .. } => Self::expr_span_lo(target),
            HirExpr::Each { iter, .. } => Self::expr_span_lo(iter),
            HirExpr::Return(Some(inner)) => Self::expr_span_lo(inner),
            _ => None,
        }
    }

    fn stmt_span_lo(stmt: &HirStmt) -> Option<u32> {
        match stmt {
            HirStmt::Let { span, .. }
            | HirStmt::Assign { span, .. }
            | HirStmt::AssignTarget { span, .. } => Some(span.lo.0),
            HirStmt::Expr(expr) => Self::expr_span_lo(expr),
        }
    }

    fn lower_block(&mut self, block: &HirBlock) -> Rvalue {
        self.drop_scopes.push(Vec::new());
        for stmt in &block.stmts {
            if self.body.blocks[self.current_block].terminator.is_some() {
                self.drop_scopes.pop();
                return Rvalue::Use(Operand::Constant(Constant::Bool(false)));
            }
            let start_block = self.current_block;
            let start_idx = self.body.blocks[start_block].instructions.len();
            let start_nodes = self.body.blocks.node_count();
            self.lower_stmt(stmt);
            if let Some(lo) = Self::stmt_span_lo(stmt) {
                let end_idx = self.body.blocks[start_block].instructions.len();
                for idx in start_idx..end_idx {
                    self.body
                        .instr_spans
                        .entry((start_block, idx))
                        .or_insert(lo);
                }
                for node_i in start_nodes..self.body.blocks.node_count() {
                    let bid = petgraph::graph::NodeIndex::new(node_i);
                    let len = self.body.blocks[bid].instructions.len();
                    for idx in 0..len {
                        self.body.instr_spans.entry((bid, idx)).or_insert(lo);
                    }
                }
            }
        }
        if self.body.blocks[self.current_block].terminator.is_some() {
            self.drop_scopes.pop();
            return Rvalue::Use(Operand::Constant(Constant::Bool(false)));
        }
        let rv = if let Some(expr) = &block.expr {
            let start_block = self.current_block;
            let start_idx = self.body.blocks[start_block].instructions.len();
            let start_nodes = self.body.blocks.node_count();
            let rv = self.lower_expr(expr);
            if let Some(lo) = Self::expr_span_lo(expr) {
                let end_idx = self.body.blocks[start_block].instructions.len();
                for idx in start_idx..end_idx {
                    self.body
                        .instr_spans
                        .entry((start_block, idx))
                        .or_insert(lo);
                }
                for node_i in start_nodes..self.body.blocks.node_count() {
                    let bid = petgraph::graph::NodeIndex::new(node_i);
                    let len = self.body.blocks[bid].instructions.len();
                    for idx in 0..len {
                        self.body.instr_spans.entry((bid, idx)).or_insert(lo);
                    }
                }
            }
            rv
        } else {
            Rvalue::Use(Operand::Constant(Constant::Bool(false)))
        };
        let yielded_local = match &rv {
            Rvalue::Use(Operand::Copy(l) | Operand::Move(l)) => Some(*l),
            _ => None,
        };
        let scope = self.drop_scopes.pop().unwrap_or_default();
        if self.body.blocks[self.current_block].terminator.is_none() {
            for (local, drop_fn) in scope.into_iter().rev() {
                if yielded_local == Some(local) {
                    self.last_yielded_drop = Some((local, drop_fn));
                } else {
                    let op = self.drop_operand_for(local);
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Call(None, drop_fn, vec![op]));
                }
            }
        }
        rv
    }

    fn lower_stmt(&mut self, stmt: &HirStmt) {
        match stmt {
            HirStmt::Let {
                name,
                def_id,
                ty,
                init,
                ..
            } => {
                if let Some(val_expr) = init {
                    let rvalue = self.lower_expr(val_expr);
                    let local = if let Some(&existing) = self.vars.get(def_id) {
                        if let Some(old_df) = self.untrack_drop(existing) {
                            self.emit_scope_drops(vec![(existing, old_df)]);
                        }
                        existing
                    } else {
                        let mut local_ty = if matches!(ty, Type::Error | Type::Var(_)) {
                            let inferred = self.infer_expr_type(val_expr);
                            if matches!(inferred, Type::Error | Type::Var(_)) {
                                ty.clone()
                            } else {
                                inferred
                            }
                        } else {
                            ty.clone()
                        };
                        if matches!(local_ty, Type::Error | Type::Var(_)) {
                            let rv_ty = self.infer_rvalue_type(&rvalue);
                            if !matches!(rv_ty, Type::Error | Type::Var(_)) {
                                local_ty = rv_ty;
                            }
                        }
                        let local = self.new_local(name.clone(), local_ty);
                        self.write_variable(*def_id, local);
                        if !self.drop_scopes.is_empty() {
                            self.local_decl_scope
                                .insert(local, self.drop_scopes.len() - 1);
                        }
                        local
                    };
                    let resolved_ty = self.body.locals[local.0].ty.clone();
                    let drop_fn = self.resolve_drop_fn_for_binding(val_expr, &resolved_ty);

                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Assign(local, rvalue));
                    if let Some(df) = drop_fn {
                        self.track_drop(local, df);
                    }
                } else if !self.vars.contains_key(def_id) {
                    let local = self.new_local(name.clone(), ty.clone());
                    self.write_variable(*def_id, local);
                    if !self.drop_scopes.is_empty() {
                        self.local_decl_scope
                            .insert(local, self.drop_scopes.len() - 1);
                    }
                }
            }
            HirStmt::Assign { def_id, expr, .. } => {
                let local = self.read_variable(*def_id);
                let is_self_assign = matches!(
                    expr,
                    HirExpr::Ident(_, src_def_id, _, _) if src_def_id == def_id
                );
                let is_inplace_grow_self = matches!(
                    expr,
                    HirExpr::Call(callee, args, _, _)
                        if matches!(
                            callee.as_ref(),
                            HirExpr::Ident(name, _, _, _)
                                if matches!(name.as_str(), "vec_push_grow" | "vec_reserve" | "strmap_put_grow")
                        )
                        && matches!(
                            args.first(),
                            Some(HirExpr::Ident(_, arg_def_id, _, _)) if arg_def_id == def_id
                        )
                );
                let rvalue = self.lower_expr(expr);
                if is_self_assign {
                    return;
                }
                if !is_inplace_grow_self {
                    if let Some(old_df) = self.untrack_drop(local) {
                        if self.body.blocks[self.current_block].terminator.is_none() {
                            let op = self.drop_operand_for(local);
                            self.body.blocks[self.current_block]
                                .instructions
                                .push(Instruction::Call(None, old_df, vec![op]));
                        }
                    }
                } else {
                    self.untrack_drop(local);
                }
                let resolved_ty = self.body.locals[local.0].ty.clone();
                let new_drop = self.resolve_drop_fn_for_binding(expr, &resolved_ty);
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(local, rvalue));
                if let Some(df) = new_drop {
                    self.track_drop(local, df);
                }
            }
            HirStmt::AssignTarget { target, expr, .. } => {
                let val_rv = self.lower_expr(expr);
                let val_ty = self.infer_expr_type(expr);
                let val_local = self.new_local("assign_val".to_string(), val_ty);
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(val_local, val_rv));
                if let HirExpr::Call(callee, args, _, _) = target {
                    if let HirExpr::Ident(name, _, _, _) = callee.as_ref() {
                        if name == "__izel_shape_get_field" && args.len() == 2 {
                            let base_rv = self.lower_expr(&args[0]);
                            let base_op = self.rvalue_to_operand(base_rv);
                            let idx_rv = self.lower_expr(&args[1]);
                            let idx_op = self.rvalue_to_operand(idx_rv);
                            self.body.blocks[self.current_block].instructions.push(
                                Instruction::Call(
                                    None,
                                    "izel_rt_shape_set".to_string(),
                                    vec![base_op, idx_op, Operand::Copy(val_local)],
                                ),
                            );
                            return;
                        }
                    }
                }
                let _ = self.lower_expr(target);
            }
            HirStmt::Expr(expr) => {
                self.last_yielded_drop = None;
                let rv = self.lower_expr(expr);
                let yielded = self.last_yielded_drop.take();
                if let (Some(df), Rvalue::Use(Operand::Move(l) | Operand::Copy(l))) =
                    (self.peek_drop_fn_for_expr(expr), rv)
                {
                    self.emit_scope_drops(vec![(l, df)]);
                } else if let Some((yl, ydf)) = yielded {
                    self.emit_scope_drops(vec![(yl, ydf)]);
                }
            }
        }
    }

    fn promote_binary_types(lhs: Type, rhs: Type) -> Type {
        use izel_typeck::type_system::PrimType;
        let int_rank = |ty: &Type| -> Option<u8> {
            match ty {
                Type::Prim(PrimType::I8 | PrimType::U8) => Some(1),
                Type::Prim(PrimType::I16 | PrimType::U16) => Some(2),
                Type::Prim(PrimType::I32 | PrimType::U32) => Some(3),
                Type::Prim(PrimType::I64 | PrimType::U64) => Some(4),
                Type::Prim(PrimType::I128 | PrimType::U128) => Some(5),
                _ => None,
            }
        };
        if matches!(lhs, Type::Prim(PrimType::F64)) || matches!(rhs, Type::Prim(PrimType::F64)) {
            Type::Prim(PrimType::F64)
        } else if matches!(lhs, Type::Prim(PrimType::F32))
            || matches!(rhs, Type::Prim(PrimType::F32))
        {
            Type::Prim(PrimType::F32)
        } else if let (Some(lr), Some(rr)) = (int_rank(&lhs), int_rank(&rhs)) {
            if rr > lr {
                rhs
            } else {
                lhs
            }
        } else if !matches!(lhs, Type::Error) {
            lhs
        } else {
            rhs
        }
    }

    fn infer_expr_type(&self, expr: &HirExpr) -> Type {
        match expr {
            HirExpr::Literal(lit) => match lit {
                izel_parser::ast::Literal::Int(_) => Type::Prim(PrimType::I32),
                izel_parser::ast::Literal::Float(_) => Type::Prim(PrimType::F64),
                izel_parser::ast::Literal::Bool(_) => Type::Prim(PrimType::Bool),
                izel_parser::ast::Literal::Str(_) | izel_parser::ast::Literal::ByteStr(_) => {
                    Type::Prim(PrimType::Str)
                }
                izel_parser::ast::Literal::Nil => Type::Prim(PrimType::Void),
            },
            HirExpr::Ident(_, def_id, ty, _) => {
                if !matches!(ty, Type::Error) {
                    ty.clone()
                } else if let Some(&local) = self.vars.get(def_id) {
                    self.body.locals[local.0].ty.clone()
                } else {
                    Type::Error
                }
            }
            HirExpr::Binary(op, left, right, ty) => {
                if !matches!(ty, Type::Error) {
                    ty.clone()
                } else {
                    match op {
                        BinaryOp::Eq
                        | BinaryOp::Ne
                        | BinaryOp::Lt
                        | BinaryOp::Le
                        | BinaryOp::Gt
                        | BinaryOp::Ge
                        | BinaryOp::And
                        | BinaryOp::Or => Type::Prim(PrimType::Bool),
                        _ => {
                            let lty = self.infer_expr_type(left);
                            let rty = self.infer_expr_type(right);
                            Self::promote_binary_types(lty, rty)
                        }
                    }
                }
            }
            HirExpr::Unary(op, inner, ty) => {
                if !matches!(ty, Type::Error) {
                    ty.clone()
                } else if matches!(op, izel_parser::ast::UnaryOp::Not) {
                    Type::Prim(PrimType::Bool)
                } else {
                    self.infer_expr_type(inner)
                }
            }
            HirExpr::Call(callee, _, _, ret_ty) => {
                if !matches!(ret_ty, Type::Error | Type::Var(_)) {
                    ret_ty.clone()
                } else if let HirExpr::Ident(name, _, callee_ty, _) = callee.as_ref() {
                    if let Type::Function { ret: r, .. } = callee_ty {
                        (**r).clone()
                    } else if let Some(known) = Self::known_alloc_return_type(name) {
                        known
                    } else {
                        ret_ty.clone()
                    }
                } else {
                    ret_ty.clone()
                }
            }
            HirExpr::Block { block, ty } => {
                if !matches!(ty, Type::Error) {
                    ty.clone()
                } else {
                    block
                        .expr
                        .as_ref()
                        .map(|e| self.infer_expr_type(e))
                        .unwrap_or(Type::Prim(PrimType::Void))
                }
            }
            HirExpr::Given {
                then_block,
                else_expr,
                ty,
                ..
            } => {
                if !matches!(ty, Type::Error) {
                    ty.clone()
                } else {
                    let then_ty = then_block
                        .expr
                        .as_ref()
                        .map(|e| self.infer_expr_type(e))
                        .unwrap_or(Type::Prim(PrimType::Void));
                    if !matches!(
                        then_ty,
                        Type::Prim(PrimType::Void | PrimType::Never) | Type::Error
                    ) {
                        then_ty
                    } else if let Some(el) = else_expr {
                        self.infer_expr_type(el)
                    } else {
                        then_ty
                    }
                }
            }
            HirExpr::Branch { arms, ty, .. } => {
                if !matches!(ty, Type::Error) {
                    ty.clone()
                } else {
                    arms.iter()
                        .map(|arm| self.infer_expr_type(&arm.body))
                        .find(|t| {
                            !matches!(
                                t,
                                Type::Prim(PrimType::Void | PrimType::Never) | Type::Error
                            )
                        })
                        .unwrap_or(Type::Prim(PrimType::Void))
                }
            }
            HirExpr::Zone { body, ty, .. } => {
                if !matches!(ty, Type::Error) {
                    ty.clone()
                } else {
                    body.expr
                        .as_ref()
                        .map(|e| self.infer_expr_type(e))
                        .unwrap_or(Type::Prim(PrimType::Void))
                }
            }
            HirExpr::Raw(_, ty) => ty.clone(),
            HirExpr::Bind { ty, .. } => ty.clone(),
            HirExpr::Cascade { ty, .. } => ty.clone(),
            HirExpr::Seek { ty, .. } => ty.clone(),
            HirExpr::Tide(_, ty) | HirExpr::Cast(_, ty) => ty.clone(),
            HirExpr::WitnessNew(_, ty) | HirExpr::Array(_, ty) | HirExpr::ArrayRepeat(_, _, ty) => {
                ty.clone()
            }
            HirExpr::Return(_) => Type::Prim(PrimType::Void),
            _ => Type::Error,
        }
    }

    fn emit_pattern_match(
        &mut self,
        pattern: &izel_parser::ast::Pattern,
        target_local: Local,
    ) -> PatternMatch {
        match pattern {
            izel_parser::ast::Pattern::Wildcard | izel_parser::ast::Pattern::Ident(_, _, _) => {
                PatternMatch::Always
            }
            izel_parser::ast::Pattern::Literal(lit) => {
                if matches!(lit, izel_parser::ast::Literal::Nil) {
                    if let Some(local_data) = self.body.locals.get(target_local.0) {
                        match local_data.ty {
                            Type::Prim(izel_typeck::type_system::PrimType::Void) => {
                                return PatternMatch::Always;
                            }
                            Type::Prim(_) => {
                                return PatternMatch::Never;
                            }
                            _ => {}
                        }
                    }
                }
                let constant = match lit {
                    izel_parser::ast::Literal::Int(v) => Constant::Int(*v),
                    izel_parser::ast::Literal::Float(v) => Constant::Float(*v),
                    izel_parser::ast::Literal::Bool(b) => Constant::Bool(*b),
                    izel_parser::ast::Literal::Str(s) => Constant::Str(s.clone()),
                    izel_parser::ast::Literal::ByteStr(b) => Constant::Bytes(b.clone()),
                    izel_parser::ast::Literal::Nil => Constant::Nil,
                };
                let cond = self.new_local(
                    "pat_eq".to_string(),
                    Type::Prim(izel_typeck::type_system::PrimType::Bool),
                );
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(
                        cond,
                        Rvalue::Binary(
                            BinOp::Eq,
                            Operand::Copy(target_local),
                            Operand::Constant(constant),
                        ),
                    ));
                PatternMatch::Cond(Operand::Copy(cond))
            }
            izel_parser::ast::Pattern::Or(pats) => {
                let saved_len = self.body.blocks[self.current_block].instructions.len();
                let mut acc: Option<Operand> = None;
                let mut saw_unsupported = false;
                for sub in pats {
                    match self.emit_pattern_match(sub, target_local) {
                        PatternMatch::Always => {
                            self.body.blocks[self.current_block]
                                .instructions
                                .truncate(saved_len);
                            return PatternMatch::Always;
                        }
                        PatternMatch::Never => {}
                        PatternMatch::Unsupported => {
                            saw_unsupported = true;
                        }
                        PatternMatch::Cond(sub_cond) => {
                            acc = Some(match acc {
                                None => sub_cond,
                                Some(prev) => {
                                    let merged = self.new_local(
                                        "pat_or".to_string(),
                                        Type::Prim(izel_typeck::type_system::PrimType::Bool),
                                    );
                                    self.body.blocks[self.current_block].instructions.push(
                                        Instruction::Assign(
                                            merged,
                                            Rvalue::Binary(BinOp::BitOr, prev, sub_cond),
                                        ),
                                    );
                                    Operand::Copy(merged)
                                }
                            });
                        }
                    }
                }
                if saw_unsupported {
                    self.body.blocks[self.current_block]
                        .instructions
                        .truncate(saved_len);
                    PatternMatch::Unsupported
                } else {
                    acc.map_or(PatternMatch::Never, PatternMatch::Cond)
                }
            }
            _ => PatternMatch::Unsupported,
        }
    }

    fn lower_expr(&mut self, expr: &HirExpr) -> Rvalue {
        match expr {
            HirExpr::Literal(lit) => {
                let constant = match lit {
                    izel_parser::ast::Literal::Int(v) => Constant::Int(*v),
                    izel_parser::ast::Literal::Float(v) => Constant::Float(*v),
                    izel_parser::ast::Literal::Bool(v) => Constant::Bool(*v),
                    izel_parser::ast::Literal::Str(s) => Constant::Str(s.clone()),
                    izel_parser::ast::Literal::ByteStr(b) => Constant::Bytes(b.clone()),
                    izel_parser::ast::Literal::Nil => Constant::Nil,
                };
                Rvalue::Use(Operand::Constant(constant))
            }
            HirExpr::Ident(ident_name, var, ty, _) => {
                let local = self.resolve_ident_local(ident_name, *var, ty);
                let local_ty = self.body.locals[local.0].ty.clone();
                if Self::is_type_copyable(&local_ty) {
                    Rvalue::Use(Operand::Copy(local))
                } else {
                    Rvalue::Use(Operand::Move(local))
                }
            }
            HirExpr::Zone { name, body, .. } => {
                self.active_zones.push(name.clone());
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::ZoneEnter(name.clone()));
                let rv = self.lower_block(body);
                if self.body.blocks[self.current_block].terminator.is_none() {
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::ZoneExit(name.clone()));
                }
                self.active_zones.pop();
                rv
            }
            HirExpr::Binary(BinaryOp::And, left, right, _) => {
                let lr = self.lower_expr(left);
                let l_op = self.rvalue_to_operand(lr);
                let res_local = self.new_local("and_tmp".to_string(), Type::Prim(PrimType::Bool));
                let rhs_bb = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let false_bb = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let join_bb = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });

                self.body.blocks.add_edge(
                    self.current_block,
                    rhs_bb,
                    ControlFlow::Conditional(true),
                );
                self.body.blocks.add_edge(
                    self.current_block,
                    false_bb,
                    ControlFlow::Conditional(false),
                );
                self.body.blocks[self.current_block].terminator =
                    Some(Terminator::SwitchInt(l_op, vec![(1, rhs_bb)], false_bb));

                self.body.blocks[false_bb]
                    .instructions
                    .push(Instruction::Assign(
                        res_local,
                        Rvalue::Use(Operand::Constant(Constant::Bool(false))),
                    ));
                self.body
                    .blocks
                    .add_edge(false_bb, join_bb, ControlFlow::Unconditional);
                self.body.blocks[false_bb].terminator = Some(Terminator::Goto(join_bb));

                let saved_drops = self.drop_scopes.clone();
                self.current_block = rhs_bb;
                self.drop_scopes.push(Vec::new());
                let rr = self.lower_expr(right);
                let rhs_scope = self.drop_scopes.pop().unwrap_or_default();
                self.emit_scope_drops(rhs_scope);
                self.drop_scopes = saved_drops;
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(res_local, rr));
                if self.body.blocks[self.current_block].terminator.is_none() {
                    self.body.blocks.add_edge(
                        self.current_block,
                        join_bb,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(join_bb));
                }

                self.current_block = join_bb;
                Rvalue::Use(Operand::Copy(res_local))
            }
            HirExpr::Binary(BinaryOp::Or, left, right, _) => {
                let lr = self.lower_expr(left);
                let l_op = self.rvalue_to_operand(lr);
                let res_local = self.new_local("or_tmp".to_string(), Type::Prim(PrimType::Bool));
                let true_bb = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let rhs_bb = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let join_bb = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });

                self.body.blocks.add_edge(
                    self.current_block,
                    true_bb,
                    ControlFlow::Conditional(true),
                );
                self.body.blocks.add_edge(
                    self.current_block,
                    rhs_bb,
                    ControlFlow::Conditional(false),
                );
                self.body.blocks[self.current_block].terminator =
                    Some(Terminator::SwitchInt(l_op, vec![(1, true_bb)], rhs_bb));

                self.body.blocks[true_bb]
                    .instructions
                    .push(Instruction::Assign(
                        res_local,
                        Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                    ));
                self.body
                    .blocks
                    .add_edge(true_bb, join_bb, ControlFlow::Unconditional);
                self.body.blocks[true_bb].terminator = Some(Terminator::Goto(join_bb));

                let saved_drops = self.drop_scopes.clone();
                self.current_block = rhs_bb;
                self.drop_scopes.push(Vec::new());
                let rr = self.lower_expr(right);
                let rhs_scope = self.drop_scopes.pop().unwrap_or_default();
                self.emit_scope_drops(rhs_scope);
                self.drop_scopes = saved_drops;
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(res_local, rr));
                if self.body.blocks[self.current_block].terminator.is_none() {
                    self.body.blocks.add_edge(
                        self.current_block,
                        join_bb,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(join_bb));
                }

                self.current_block = join_bb;
                Rvalue::Use(Operand::Copy(res_local))
            }
            HirExpr::Binary(op, left, right, res_ty) => {
                self.last_yielded_drop = None;
                let lr = self.lower_expr(left);
                let l_df = self.take_yielded_or_peek_drop_fn(left);
                let l_op = self.rvalue_to_operand(lr);
                let mut bin_temps: Vec<(Local, String)> = Vec::new();
                if let (Some(d), Operand::Copy(l) | Operand::Move(l)) = (l_df, &l_op) {
                    bin_temps.push((*l, d));
                }
                self.last_yielded_drop = None;
                let rr = self.lower_expr(right);
                let r_df = self.take_yielded_or_peek_drop_fn(right);
                let r_op = self.rvalue_to_operand(rr);
                if let (Some(d), Operand::Copy(l) | Operand::Move(l)) = (r_df, &r_op) {
                    bin_temps.push((*l, d));
                }

                let mir_op = match op {
                    BinaryOp::Add => BinOp::Add,
                    BinaryOp::Sub => BinOp::Sub,
                    BinaryOp::Mul => BinOp::Mul,
                    BinaryOp::Div => BinOp::Div,
                    BinaryOp::Rem => BinOp::Rem,
                    BinaryOp::BitAnd => BinOp::BitAnd,
                    BinaryOp::BitOr => BinOp::BitOr,
                    BinaryOp::BitXor => BinOp::BitXor,
                    BinaryOp::Shl => BinOp::Shl,
                    BinaryOp::Shr => BinOp::Shr,
                    BinaryOp::Eq => BinOp::Eq,
                    BinaryOp::Ne => BinOp::Ne,
                    BinaryOp::Lt => BinOp::Lt,
                    BinaryOp::Le => BinOp::Le,
                    BinaryOp::Gt => BinOp::Gt,
                    BinaryOp::Ge => BinOp::Ge,
                    _ => BinOp::Add,
                };
                if !bin_temps.is_empty() {
                    let bin_res = self.new_local("bin_tmp".to_string(), res_ty.clone());
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Assign(
                            bin_res,
                            Rvalue::Binary(mir_op, l_op, r_op),
                        ));
                    for (yl, ydf) in bin_temps {
                        self.body.blocks[self.current_block]
                            .instructions
                            .push(Instruction::Call(None, ydf, vec![Operand::Copy(yl)]));
                    }
                    Rvalue::Use(Operand::Copy(bin_res))
                } else {
                    Rvalue::Binary(mir_op, l_op, r_op)
                }
            }
            HirExpr::Unary(op, inner, _) => match op {
                UnaryOp::Ref(is_mut) => {
                    if let HirExpr::Ident(ident_name, def_id, ty, _) = inner.as_ref() {
                        let local = self.resolve_ident_local(ident_name, *def_id, ty);
                        Rvalue::Ref(local, *is_mut)
                    } else {
                        let rv = self.lower_expr(inner);
                        let op_val = self.rvalue_to_operand(rv);
                        let ty = self.operand_type(&op_val);
                        let temp = self.new_local("ref_tmp".to_string(), ty);
                        self.body.blocks[self.current_block]
                            .instructions
                            .push(Instruction::Assign(temp, Rvalue::Use(op_val)));
                        Rvalue::Ref(temp, *is_mut)
                    }
                }
                UnaryOp::Deref => {
                    let rv = self.lower_expr(inner);
                    let op_val = self.rvalue_to_operand(rv);
                    Rvalue::Use(op_val)
                }
                UnaryOp::Neg => {
                    let rv = self.lower_expr(inner);
                    let op_val = self.rvalue_to_operand(rv);
                    Rvalue::Unary(UnOp::Neg, op_val)
                }
                UnaryOp::Not | UnaryOp::BitNot => {
                    let rv = self.lower_expr(inner);
                    let op_val = self.rvalue_to_operand(rv);
                    Rvalue::Unary(UnOp::Not, op_val)
                }
            },
            HirExpr::Call(callee, args, requires, ret_ty) => {
                let mut operands = Vec::new();
                let mut temp_drops: Vec<(usize, Local, String)> = Vec::new();
                for (idx, arg) in args.iter().enumerate() {
                    self.last_yielded_drop = None;
                    let rv = self.lower_expr(arg);
                    let arg_yielded = self.last_yielded_drop.take();
                    let op = self.rvalue_to_operand(rv);
                    if let Some((yl, ydf)) = arg_yielded {
                        temp_drops.push((idx, yl, ydf));
                    } else if let HirExpr::Call(arg_callee, _, _, _) = arg {
                        if let HirExpr::Ident(arg_callee_name, _, _, _) = arg_callee.as_ref() {
                            if let Some(df) = Self::auto_drop_fn_for_call(arg_callee_name) {
                                if let Operand::Copy(l) | Operand::Move(l) = op {
                                    temp_drops.push((idx, l, df.to_string()));
                                }
                            }
                        }
                    }
                    operands.push(op);
                }

                // Emit runtime assertions for @requires when runtime checking is enabled.
                if self.check_contracts {
                    for req in requires {
                        let req_rv = self.lower_expr(req);
                        let req_op = self.rvalue_to_operand(req_rv);
                        self.body.blocks[self.current_block].instructions.push(
                            Instruction::Assert(req_op, "precondition violation".to_string()),
                        );
                    }
                }

                let callee_name = if let HirExpr::Ident(name, _, _, _) = &**callee {
                    name.clone()
                } else {
                    "unknown".to_string()
                };

                let arg1_is_witness = matches!(
                    args.get(1),
                    Some(HirExpr::Ident(
                        _,
                        _,
                        Type::Witness(..) | Type::BuiltinWitness(..),
                        _
                    ))
                );
                if self.check_contracts
                    && callee_name == "divide"
                    && operands.len() >= 2
                    && !arg1_is_witness
                {
                    let nz_local = self.new_local("nz_chk".to_string(), Type::Prim(PrimType::Bool));
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Assign(
                            nz_local,
                            Rvalue::Binary(
                                BinOp::Ne,
                                operands[1].clone(),
                                Operand::Constant(Constant::Int(0)),
                            ),
                        ));
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Assert(
                            Operand::Move(nz_local),
                            "division by zero: NonZero<i32> invariant violated".to_string(),
                        ));
                }

                let consumed = Self::consumed_arg_indices(&callee_name);
                let preserves_arg0 = matches!(
                    callee_name.as_str(),
                    "vec_push_grow" | "vec_reserve" | "strmap_put_grow"
                );
                let is_drop_hook = self.drop_hooks.values().any(|f| f == &callee_name);
                for (idx, op) in operands.iter().enumerate() {
                    if let Operand::Copy(l) | Operand::Move(l) = op {
                        let is_matching_drop_hook = is_drop_hook
                            && matches!(
                                self.body.locals.get(l.0).map(|d| &d.ty),
                                Some(Type::Adt(d)) if self.drop_hooks.get(d).is_some_and(|f| f == &callee_name)
                            );
                        if consumed.contains(&idx)
                            || (idx == 0 && preserves_arg0)
                            || is_matching_drop_hook
                        {
                            self.untrack_drop(*l);
                        }
                    }
                }
                let ret_rv = if let Type::Prim(PrimType::Void) = ret_ty {
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Call(None, callee_name, operands));
                    Rvalue::Use(Operand::Constant(Constant::Bool(false)))
                } else {
                    let local = self.new_local("call_tmp".to_string(), ret_ty.clone());
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Call(Some(local), callee_name, operands));
                    Rvalue::Use(Operand::Move(local))
                };
                if self.body.blocks[self.current_block].terminator.is_none() {
                    for (idx, tmp_local, df) in temp_drops.into_iter().rev() {
                        if consumed.contains(&idx) || (idx == 0 && preserves_arg0) {
                            continue;
                        }
                        let drop_op = self.drop_operand_for(tmp_local);
                        self.body.blocks[self.current_block]
                            .instructions
                            .push(Instruction::Call(None, df, vec![drop_op]));
                    }
                }
                ret_rv
            }
            HirExpr::Return(expr) => {
                if let Some(e) = expr {
                    if let HirExpr::Call(callee, args, _, _) = &**e {
                        // Check for TCO
                        let is_self_tail_call = matches!(
                            &**callee,
                            HirExpr::Ident(name, def_id, _, _)
                                if name == &self.forge_name && *def_id == self.forge_def_id
                        ) && args.len() == self.param_defs.len()
                            && self.active_zones.is_empty()
                            && !self.has_pending_drops()
                            && !(self.check_contracts
                                && (!self.current_ensures.is_empty() || self.has_requires));
                        if is_self_tail_call {
                            // TCO transformation:
                            let mut arg_ops: Vec<Operand> = Vec::new();
                            for arg in args {
                                let rv = self.lower_expr(arg);
                                arg_ops.push(self.rvalue_to_operand(rv));
                            }
                            if self.body.blocks[self.current_block].terminator.is_none() {
                                // Re-assign params via temporaries to preserve parallel-copy semantics
                                let mut tmps = Vec::with_capacity(arg_ops.len());
                                for (i, op) in arg_ops.iter().enumerate() {
                                    let tmp_ty = self.body.locals[i].ty.clone();
                                    let tmp = self.new_local(format!("tco_p{}", i), tmp_ty);
                                    self.body.blocks[self.current_block]
                                        .instructions
                                        .push(Instruction::Assign(tmp, Rvalue::Use(op.clone())));
                                    tmps.push(tmp);
                                }
                                for (i, tmp) in tmps.into_iter().enumerate() {
                                    self.body.blocks[self.current_block].instructions.push(
                                        Instruction::Assign(
                                            Local(i),
                                            Rvalue::Use(Operand::Copy(tmp)),
                                        ),
                                    );
                                }
                                self.body.blocks.add_edge(
                                    self.current_block,
                                    self.header,
                                    ControlFlow::Unconditional,
                                );
                                self.body.blocks[self.current_block].terminator =
                                    Some(Terminator::Goto(self.header));
                            }
                            return Rvalue::Use(Operand::Constant(Constant::Int(0)));
                        }
                    }
                    self.last_yielded_drop = None;
                    let rv = self.lower_expr(e);
                    self.last_yielded_drop = None;
                    let op = self.rvalue_to_operand(rv);

                    // Emit runtime assertions for @ensures on explicit returns.
                    if self.check_contracts && !self.current_ensures.is_empty() {
                        for ens in self.current_ensures.clone() {
                            let substituted = self.substitute_result_expr(&ens, e);
                            let ens_rv = self.lower_expr(&substituted);
                            let ens_op = self.rvalue_to_operand(ens_rv);
                            self.body.blocks[self.current_block].instructions.push(
                                Instruction::Assert(ens_op, "postcondition violation".to_string()),
                            );
                        }
                    }

                    let skip = match &op {
                        Operand::Copy(l) | Operand::Move(l) => Some(*l),
                        _ => None,
                    };
                    self.emit_drops_from_depth(0, skip);
                    self.emit_zone_exits_from(0);
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Return(Some(op)));
                    Rvalue::Use(Operand::Constant(Constant::Int(0)))
                } else {
                    self.emit_drops_from_depth(0, None);
                    self.emit_zone_exits_from(0);
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Return(None));
                    Rvalue::Use(Operand::Constant(Constant::Int(0)))
                }
            }
            HirExpr::Given {
                cond,
                then_block,
                else_expr,
                ..
            } => {
                let cond_rv = self.lower_expr(cond);
                let cond_op = self.rvalue_to_operand(cond_rv);

                let then_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let else_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let join_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });

                self.body.blocks.add_edge(
                    self.current_block,
                    then_id,
                    ControlFlow::Conditional(true),
                );
                self.body.blocks.add_edge(
                    self.current_block,
                    else_id,
                    ControlFlow::Conditional(false),
                );
                self.body.blocks[self.current_block].terminator =
                    Some(Terminator::SwitchInt(cond_op, vec![(1, then_id)], else_id));

                let has_else = else_expr.is_some();
                let then_ty = then_block
                    .expr
                    .as_ref()
                    .map(|e| self.infer_expr_type(e))
                    .unwrap_or(Type::Prim(izel_typeck::type_system::PrimType::Void));
                let res_ty = if !matches!(
                    then_ty,
                    Type::Prim(
                        izel_typeck::type_system::PrimType::Void
                            | izel_typeck::type_system::PrimType::Never
                    ) | Type::Error
                ) {
                    then_ty
                } else if let Some(el) = else_expr {
                    self.infer_expr_type(el)
                } else {
                    then_ty
                };
                let needs_res = has_else
                    && !matches!(
                        res_ty,
                        Type::Prim(
                            izel_typeck::type_system::PrimType::Void
                                | izel_typeck::type_system::PrimType::Never
                        )
                    );
                let res_local = if needs_res {
                    Some(self.new_local("given_res".to_string(), res_ty))
                } else {
                    None
                };

                let mut merged_drop_scopes = self.drop_scopes.clone();
                let saved_drop_scopes = self.drop_scopes.clone();
                self.current_block = then_id;
                self.last_yielded_drop = None;
                let then_rv = self.lower_block(then_block);
                let then_yielded = self.last_yielded_drop.take();
                let then_df = then_yielded.map(|(_, d)| d).or_else(|| {
                    then_block
                        .expr
                        .as_deref()
                        .and_then(|t| self.peek_drop_fn_for_expr(t))
                });
                if self.body.blocks[self.current_block].terminator.is_none() {
                    Self::intersect_drop_scopes(&mut merged_drop_scopes, &self.drop_scopes);
                    if let Some(rl) = res_local {
                        self.body.blocks[self.current_block]
                            .instructions
                            .push(Instruction::Assign(rl, then_rv));
                    }
                    self.body.blocks.add_edge(
                        self.current_block,
                        join_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(join_id));
                }

                self.drop_scopes = saved_drop_scopes;
                self.current_block = else_id;
                self.last_yielded_drop = None;
                let mut else_df = None;
                if let Some(el) = else_expr {
                    let else_rv = self.lower_expr(el);
                    let else_yielded = self.last_yielded_drop.take();
                    else_df = else_yielded
                        .map(|(_, d)| d)
                        .or_else(|| self.peek_drop_fn_for_expr(el));
                    if self.body.blocks[self.current_block].terminator.is_none() {
                        if let Some(rl) = res_local {
                            self.body.blocks[self.current_block]
                                .instructions
                                .push(Instruction::Assign(rl, else_rv));
                        }
                    }
                }
                if self.body.blocks[self.current_block].terminator.is_none() {
                    Self::intersect_drop_scopes(&mut merged_drop_scopes, &self.drop_scopes);
                    self.body.blocks.add_edge(
                        self.current_block,
                        join_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(join_id));
                }

                self.drop_scopes = merged_drop_scopes;
                self.current_block = join_id;

                if let Some(rl) = res_local {
                    if let (Some(tdf), Some(edf)) = (then_df, else_df) {
                        if tdf == edf {
                            self.last_yielded_drop = Some((rl, tdf));
                        }
                    }
                    Rvalue::Use(Operand::Copy(rl))
                } else {
                    Rvalue::Use(Operand::Constant(Constant::Int(0)))
                }
            }
            HirExpr::While { cond, body } => {
                let cond_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let body_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let exit_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });

                self.body
                    .blocks
                    .add_edge(self.current_block, cond_id, ControlFlow::Unconditional);
                self.body.blocks[self.current_block].terminator = Some(Terminator::Goto(cond_id));

                self.current_block = cond_id;
                let cond_rv = self.lower_expr(cond);
                let cond_op = self.rvalue_to_operand(cond_rv);
                let cond_eval_end = self.current_block;
                self.body
                    .blocks
                    .add_edge(cond_eval_end, body_id, ControlFlow::Conditional(true));
                self.body
                    .blocks
                    .add_edge(cond_eval_end, exit_id, ControlFlow::Conditional(false));
                self.body.blocks[cond_eval_end].terminator =
                    Some(Terminator::SwitchInt(cond_op, vec![(1, body_id)], exit_id));

                let saved_drop_scopes = self.drop_scopes.clone();
                self.current_block = body_id;
                self.loop_stack.push((
                    cond_id,
                    exit_id,
                    self.drop_scopes.len(),
                    self.active_zones.len(),
                ));
                self.lower_block(body);
                self.loop_stack.pop();
                let mut merged = saved_drop_scopes;
                Self::intersect_drop_scopes(&mut merged, &self.drop_scopes);
                self.drop_scopes = merged;
                if self.body.blocks[self.current_block].terminator.is_none() {
                    self.body.blocks.add_edge(
                        self.current_block,
                        cond_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(cond_id));
                }

                self.current_block = exit_id;
                Rvalue::Use(Operand::Constant(Constant::Bool(false)))
            }
            HirExpr::Loop { body } => {
                let body_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let exit_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });

                self.body
                    .blocks
                    .add_edge(self.current_block, body_id, ControlFlow::Unconditional);
                self.body.blocks[self.current_block].terminator = Some(Terminator::Goto(body_id));

                let saved_drop_scopes = self.drop_scopes.clone();
                self.current_block = body_id;
                self.loop_stack.push((
                    body_id,
                    exit_id,
                    self.drop_scopes.len(),
                    self.active_zones.len(),
                ));
                self.lower_block(body);
                self.loop_stack.pop();
                let mut merged = saved_drop_scopes;
                Self::intersect_drop_scopes(&mut merged, &self.drop_scopes);
                self.drop_scopes = merged;
                if self.body.blocks[self.current_block].terminator.is_none() {
                    self.body.blocks.add_edge(
                        self.current_block,
                        body_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(body_id));
                }

                self.current_block = exit_id;
                Rvalue::Use(Operand::Constant(Constant::Bool(false)))
            }
            HirExpr::Each { var, iter, body } => {
                let iter_rv = self.lower_expr(iter);
                let iter_op = match self.rvalue_to_operand(iter_rv) {
                    Operand::Move(l) => {
                        let ref_local = self.new_local(
                            "each_iter_ref".to_string(),
                            Type::Pointer(
                                Box::new(self.body.locals[l.0].ty.clone()),
                                false,
                                izel_typeck::type_system::Lifetime::Static,
                            ),
                        );
                        self.body.blocks[self.current_block]
                            .instructions
                            .push(Instruction::Assign(ref_local, Rvalue::Ref(l, false)));
                        Operand::Copy(ref_local)
                    }
                    other => other,
                };

                let cond_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let body_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });
                let exit_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });

                self.body
                    .blocks
                    .add_edge(self.current_block, cond_id, ControlFlow::Unconditional);
                self.body.blocks[self.current_block].terminator = Some(Terminator::Goto(cond_id));

                let cond_callee = if matches!(
                    iter.as_ref(),
                    HirExpr::Literal(izel_parser::ast::Literal::Nil)
                ) {
                    "unknown"
                } else {
                    "iter_has_next"
                };
                let cond_local =
                    self.new_local("each_cond".to_string(), Type::Prim(PrimType::Bool));
                self.body.blocks[cond_id]
                    .instructions
                    .push(Instruction::Call(
                        Some(cond_local),
                        cond_callee.to_string(),
                        vec![iter_op.clone()],
                    ));
                self.body
                    .blocks
                    .add_edge(cond_id, body_id, ControlFlow::Conditional(true));
                self.body
                    .blocks
                    .add_edge(cond_id, exit_id, ControlFlow::Conditional(false));
                self.body.blocks[cond_id].terminator = Some(Terminator::SwitchInt(
                    Operand::Move(cond_local),
                    vec![(1, body_id)],
                    exit_id,
                ));

                let item_local = self.new_local(var.clone(), Type::Prim(PrimType::I32));
                self.body.blocks[body_id]
                    .instructions
                    .push(Instruction::Call(
                        Some(item_local),
                        "iter_next".to_string(),
                        vec![iter_op],
                    ));

                let saved_drop_scopes = self.drop_scopes.clone();
                self.current_block = body_id;
                self.active_each_vars.push((var.clone(), item_local));
                self.loop_stack.push((
                    cond_id,
                    exit_id,
                    self.drop_scopes.len(),
                    self.active_zones.len(),
                ));
                self.lower_block(body);
                self.loop_stack.pop();
                self.active_each_vars.pop();
                let mut merged = saved_drop_scopes;
                Self::intersect_drop_scopes(&mut merged, &self.drop_scopes);
                self.drop_scopes = merged;
                if self.body.blocks[self.current_block].terminator.is_none() {
                    self.body.blocks.add_edge(
                        self.current_block,
                        cond_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(cond_id));
                }

                self.current_block = exit_id;
                Rvalue::Use(Operand::Constant(Constant::Bool(false)))
            }
            HirExpr::Break => {
                if let Some(&(_, exit_id, drop_depth, zone_depth)) = self.loop_stack.last() {
                    self.emit_drops_from_depth(drop_depth, None);
                    self.emit_zone_exits_from(zone_depth);
                    self.body.blocks.add_edge(
                        self.current_block,
                        exit_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(exit_id));
                }
                Rvalue::Use(Operand::Constant(Constant::Bool(false)))
            }
            HirExpr::Next => {
                if let Some(&(continue_id, _, drop_depth, zone_depth)) = self.loop_stack.last() {
                    self.emit_drops_from_depth(drop_depth, None);
                    self.emit_zone_exits_from(zone_depth);
                    self.body.blocks.add_edge(
                        self.current_block,
                        continue_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(continue_id));
                }
                Rvalue::Use(Operand::Constant(Constant::Bool(false)))
            }
            HirExpr::Block { block, .. } => self.lower_block(block),
            HirExpr::Branch { target, arms, ty } => {
                let target_rv = self.lower_expr(target);
                let target_op = self.rvalue_to_operand(target_rv);
                let tmp_ty = self.operand_type(&target_op);
                let target_local = self.new_local("branch_target".to_string(), tmp_ty);
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(target_local, Rvalue::Use(target_op)));

                let join_id = self.body.blocks.add_node(BasicBlock {
                    instructions: Vec::new(),
                    terminator: None,
                });

                if arms.is_empty() {
                    self.body.blocks.add_edge(
                        self.current_block,
                        join_id,
                        ControlFlow::Unconditional,
                    );
                    self.body.blocks[self.current_block].terminator =
                        Some(Terminator::Goto(join_id));
                    self.current_block = join_id;
                    return Rvalue::Use(Operand::Constant(Constant::Int(0)));
                }

                let branch_res_ty = if !matches!(ty, Type::Error) {
                    ty.clone()
                } else {
                    arms.iter()
                        .map(|a| self.infer_expr_type(&a.body))
                        .find(|t| {
                            !matches!(
                                t,
                                Type::Error
                                    | Type::Prim(
                                        izel_typeck::type_system::PrimType::Void
                                            | izel_typeck::type_system::PrimType::Never
                                    )
                            )
                        })
                        .unwrap_or_else(|| self.infer_expr_type(&arms[0].body))
                };
                let branch_res = if matches!(
                    branch_res_ty,
                    Type::Prim(
                        izel_typeck::type_system::PrimType::Void
                            | izel_typeck::type_system::PrimType::Never
                    )
                ) {
                    None
                } else {
                    Some(self.new_local("branch_res".to_string(), branch_res_ty))
                };

                let mut test_blocks = Vec::with_capacity(arms.len());
                test_blocks.push(self.current_block);
                for _ in 1..arms.len() {
                    test_blocks.push(self.body.blocks.add_node(BasicBlock {
                        instructions: Vec::new(),
                        terminator: None,
                    }));
                }

                let mut merged_arm_drops = self.drop_scopes.clone();
                let mut branch_df: Option<String> = None;
                let mut branch_df_valid = true;

                for (idx, arm) in arms.iter().enumerate() {
                    self.current_block = test_blocks[idx];
                    let next_bb = if idx + 1 < arms.len() {
                        test_blocks[idx + 1]
                    } else {
                        join_id
                    };

                    match self.emit_pattern_match(&arm.pattern, target_local) {
                        PatternMatch::Always => {}
                        PatternMatch::Cond(pat_cond) => {
                            let matched_bb = self.body.blocks.add_node(BasicBlock {
                                instructions: Vec::new(),
                                terminator: None,
                            });
                            self.body.blocks.add_edge(
                                self.current_block,
                                matched_bb,
                                ControlFlow::Conditional(true),
                            );
                            self.body.blocks.add_edge(
                                self.current_block,
                                next_bb,
                                ControlFlow::Conditional(false),
                            );
                            self.body.blocks[self.current_block].terminator = Some(
                                Terminator::SwitchInt(pat_cond, vec![(1, matched_bb)], next_bb),
                            );
                            self.current_block = matched_bb;
                        }
                        PatternMatch::Never | PatternMatch::Unsupported => {
                            self.body.blocks.add_edge(
                                self.current_block,
                                next_bb,
                                ControlFlow::Unconditional,
                            );
                            self.body.blocks[self.current_block].terminator =
                                Some(Terminator::Goto(next_bb));
                            continue;
                        }
                    }

                    let saved_arm_drops = self.drop_scopes.clone();
                    self.drop_scopes.push(Vec::new());
                    for (name, def_id, bty) in &arm.bindings {
                        let local = self.new_local(name.clone(), bty.clone());
                        self.write_variable(*def_id, local);
                        self.local_decl_scope
                            .insert(local, self.drop_scopes.len() - 1);
                        self.body.blocks[self.current_block].instructions.push(
                            Instruction::Assign(local, Rvalue::Use(Operand::Copy(target_local))),
                        );
                    }

                    if let Some(guard) = &arm.guard {
                        let guard_rv = self.lower_expr(guard);
                        let guard_op = self.rvalue_to_operand(guard_rv);
                        let body_bb = self.body.blocks.add_node(BasicBlock {
                            instructions: Vec::new(),
                            terminator: None,
                        });
                        self.body.blocks.add_edge(
                            self.current_block,
                            body_bb,
                            ControlFlow::Conditional(true),
                        );
                        self.body.blocks.add_edge(
                            self.current_block,
                            next_bb,
                            ControlFlow::Conditional(false),
                        );
                        self.body.blocks[self.current_block].terminator =
                            Some(Terminator::SwitchInt(guard_op, vec![(1, body_bb)], next_bb));
                        self.current_block = body_bb;
                    }

                    self.last_yielded_drop = None;
                    let arm_rv = self.lower_expr(&arm.body);
                    let arm_df = self.take_yielded_or_peek_drop_fn(&arm.body);
                    let arm_scope = self.drop_scopes.pop().unwrap_or_default();
                    if self.body.blocks[self.current_block].terminator.is_none() {
                        Self::intersect_drop_scopes(&mut merged_arm_drops, &self.drop_scopes);
                        if branch_df_valid {
                            match (&branch_df, arm_df) {
                                (None, Some(df)) => branch_df = Some(df),
                                (Some(prev), Some(df)) if *prev == df => {}
                                _ => {
                                    branch_df = None;
                                    branch_df_valid = false;
                                }
                            }
                        }
                        if let Some(br) = branch_res {
                            self.body.blocks[self.current_block]
                                .instructions
                                .push(Instruction::Assign(br, arm_rv));
                        }
                        self.emit_scope_drops(arm_scope);
                        self.body.blocks.add_edge(
                            self.current_block,
                            join_id,
                            ControlFlow::Unconditional,
                        );
                        self.body.blocks[self.current_block].terminator =
                            Some(Terminator::Goto(join_id));
                    }
                    self.drop_scopes = saved_arm_drops;
                }

                self.drop_scopes = merged_arm_drops;
                self.current_block = join_id;
                if let Some(br) = branch_res {
                    if let Some(df) = branch_df {
                        self.last_yielded_drop = Some((br, df));
                    }
                    Rvalue::Use(Operand::Copy(br))
                } else {
                    Rvalue::Use(Operand::Constant(Constant::Int(0)))
                }
            }
            HirExpr::Raw(inner, _) | HirExpr::Tide(inner, _) => self.lower_expr(inner),
            HirExpr::Cast(inner, ty) => {
                let rv = self.lower_expr(inner);
                let op = self.rvalue_to_operand(rv);
                let temp = self.new_local("_cast".to_string(), ty.clone());
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(temp, Rvalue::Cast(op, ty.clone())));
                Rvalue::Use(Operand::Move(temp))
            }
            HirExpr::Bind { params, body, .. } => {
                let prev_len = self.active_bind_params.len();
                for (i, p) in params.iter().enumerate() {
                    self.active_bind_params.push(p.clone());
                    let local = self.new_local(p.clone(), Type::Error);
                    self.body.blocks[self.current_block]
                        .instructions
                        .push(Instruction::Assign(
                            local,
                            Rvalue::Use(Operand::Constant(Constant::Int(i as i128))),
                        ));
                }
                let rv = self.lower_expr(body);
                self.active_bind_params.truncate(prev_len);
                rv
            }
            HirExpr::Cascade { expr, context, .. } => {
                if let Some(ctx) = context {
                    let ctx_rv = self.lower_expr(ctx);
                    let _ = self.rvalue_to_operand(ctx_rv);
                }
                self.lower_expr(expr)
            }
            HirExpr::Seek {
                body,
                catch_var,
                catch_body,
                ..
            } => {
                let try_rv = self.lower_block(body);
                if let Some(cb) = catch_body {
                    let try_end = self.current_block;
                    let catch_bb = self.body.blocks.add_node(BasicBlock {
                        instructions: Vec::new(),
                        terminator: None,
                    });
                    let join_bb = self.body.blocks.add_node(BasicBlock {
                        instructions: Vec::new(),
                        terminator: None,
                    });
                    if self.body.blocks[try_end].terminator.is_none() {
                        self.body.blocks.add_edge(
                            try_end,
                            catch_bb,
                            ControlFlow::Conditional(false),
                        );
                        self.body
                            .blocks
                            .add_edge(try_end, join_bb, ControlFlow::Conditional(true));
                        self.body.blocks[try_end].terminator = Some(Terminator::SwitchInt(
                            Operand::Constant(Constant::Bool(true)),
                            vec![(1, join_bb)],
                            catch_bb,
                        ));
                    }

                    let saved_seek_drops = self.drop_scopes.clone();
                    self.current_block = catch_bb;
                    if let Some(var_name) = catch_var {
                        let local = self.new_local(var_name.clone(), Type::Error);
                        self.body.blocks[self.current_block].instructions.push(
                            Instruction::Assign(
                                local,
                                Rvalue::Use(Operand::Constant(Constant::Int(0))),
                            ),
                        );
                    }
                    self.lower_block(cb);
                    if self.body.blocks[self.current_block].terminator.is_none() {
                        self.body.blocks.add_edge(
                            self.current_block,
                            join_bb,
                            ControlFlow::Unconditional,
                        );
                        self.body.blocks[self.current_block].terminator =
                            Some(Terminator::Goto(join_bb));
                    }
                    self.drop_scopes = saved_seek_drops;
                    self.current_block = join_bb;
                }
                try_rv
            }
            HirExpr::WitnessNew(_, _) => Rvalue::Use(Operand::Constant(Constant::Int(0))),
            HirExpr::Array(elems, _) => {
                let ops = elems
                    .iter()
                    .map(|elem| {
                        let rv = self.lower_expr(elem);
                        self.rvalue_to_operand(rv)
                    })
                    .collect();
                Rvalue::Array(ops)
            }
            HirExpr::ArrayRepeat(val, count, _) => {
                let val_rv = self.lower_expr(val);
                let val_op = self.rvalue_to_operand(val_rv);
                let ops = match Self::eval_hir_const_int(count) {
                    Some(n) if (0..=256).contains(&n) => vec![val_op; n as usize],
                    _ => {
                        self.body.blocks[self.current_block].instructions.push(
                            Instruction::Assert(
                                Operand::Constant(Constant::Bool(false)),
                                "invalid array repeat count".to_string(),
                            ),
                        );
                        vec![]
                    }
                };
                Rvalue::Array(ops)
            }
        }
    }

    fn int_width_and_signedness(ty: &Type) -> (u32, bool) {
        match ty {
            Type::Prim(PrimType::I8) => (8, false),
            Type::Prim(PrimType::U8) => (8, true),
            Type::Prim(PrimType::I16) => (16, false),
            Type::Prim(PrimType::U16) => (16, true),
            Type::Prim(PrimType::I32) => (32, false),
            Type::Prim(PrimType::U32) => (32, true),
            Type::Prim(PrimType::U64) => (64, true),
            Type::Prim(PrimType::I128) => (128, false),
            Type::Prim(PrimType::U128) => (128, true),
            _ => (64, false),
        }
    }

    fn normalize_const_int(val: i128, bits: u32, is_unsigned: bool) -> i128 {
        if bits >= 128 {
            return val;
        }
        let mask = (1u128 << bits) - 1;
        let masked = (val as u128) & mask;
        if is_unsigned {
            masked as i128
        } else {
            let shift = 128 - bits;
            ((masked << shift) as i128) >> shift
        }
    }

    fn eval_hir_const_int(expr: &HirExpr) -> Option<i128> {
        match expr {
            HirExpr::Literal(izel_parser::ast::Literal::Int(n)) => Some(*n),
            HirExpr::Unary(izel_parser::ast::UnaryOp::Neg, inner, ty) => {
                let (bits, is_unsigned) = Self::int_width_and_signedness(ty);
                let v = Self::eval_hir_const_int(inner)?.wrapping_neg();
                Some(Self::normalize_const_int(v, bits, is_unsigned))
            }
            HirExpr::Unary(izel_parser::ast::UnaryOp::BitNot, inner, ty) => {
                let (bits, is_unsigned) = Self::int_width_and_signedness(ty);
                let v = !Self::eval_hir_const_int(inner)?;
                Some(Self::normalize_const_int(v, bits, is_unsigned))
            }
            HirExpr::Binary(op, l, r, ty) => {
                let (bits, is_unsigned) = Self::int_width_and_signedness(ty);
                let lv = Self::normalize_const_int(Self::eval_hir_const_int(l)?, bits, is_unsigned);
                let rv = Self::normalize_const_int(Self::eval_hir_const_int(r)?, bits, is_unsigned);
                let signed_min_div_neg1 =
                    !is_unsigned && bits < 128 && lv == -(1i128 << (bits - 1)) && rv == -1;
                let raw = match op {
                    izel_parser::ast::BinaryOp::Add => lv.wrapping_add(rv),
                    izel_parser::ast::BinaryOp::Sub => lv.wrapping_sub(rv),
                    izel_parser::ast::BinaryOp::Mul => lv.wrapping_mul(rv),
                    izel_parser::ast::BinaryOp::Div if !signed_min_div_neg1 => {
                        if is_unsigned {
                            let mask = if bits == 128 {
                                u128::MAX
                            } else {
                                (1u128 << bits) - 1
                            };
                            ((lv as u128) & mask).checked_div((rv as u128) & mask)? as i128
                        } else {
                            lv.checked_div(rv)?
                        }
                    }
                    izel_parser::ast::BinaryOp::Rem if !signed_min_div_neg1 => {
                        if is_unsigned {
                            let mask = if bits == 128 {
                                u128::MAX
                            } else {
                                (1u128 << bits) - 1
                            };
                            ((lv as u128) & mask).checked_rem((rv as u128) & mask)? as i128
                        } else {
                            lv.checked_rem(rv)?
                        }
                    }
                    izel_parser::ast::BinaryOp::BitAnd => lv & rv,
                    izel_parser::ast::BinaryOp::BitOr => lv | rv,
                    izel_parser::ast::BinaryOp::BitXor => lv ^ rv,
                    izel_parser::ast::BinaryOp::Shl if (0..i128::from(bits)).contains(&rv) => {
                        lv.wrapping_shl(rv as u32)
                    }
                    izel_parser::ast::BinaryOp::Shr if (0..i128::from(bits)).contains(&rv) => {
                        if is_unsigned {
                            let mask = if bits == 128 {
                                u128::MAX
                            } else {
                                (1u128 << bits) - 1
                            };
                            (((lv as u128) & mask) >> (rv as u32)) as i128
                        } else {
                            lv.wrapping_shr(rv as u32)
                        }
                    }
                    _ => return None,
                };
                Some(Self::normalize_const_int(raw, bits, is_unsigned))
            }
            HirExpr::Cast(inner, ty) => match ty {
                Type::Prim(
                    PrimType::I8
                    | PrimType::U8
                    | PrimType::I16
                    | PrimType::U16
                    | PrimType::I32
                    | PrimType::U32
                    | PrimType::I64
                    | PrimType::U64
                    | PrimType::I128
                    | PrimType::U128,
                ) => {
                    let (bits, is_unsigned) = Self::int_width_and_signedness(ty);
                    let v = match inner.as_ref() {
                        HirExpr::Literal(izel_parser::ast::Literal::Bool(b)) => i128::from(*b),
                        HirExpr::Literal(izel_parser::ast::Literal::Float(f)) if f.is_finite() => {
                            *f as i128
                        }
                        _ => Self::eval_hir_const_int(inner)?,
                    };
                    Some(Self::normalize_const_int(v, bits, is_unsigned))
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn rvalue_to_operand(&mut self, rvalue: Rvalue) -> Operand {
        match rvalue {
            Rvalue::Use(op) => op,
            _ => {
                let temp_ty = self.infer_rvalue_type(&rvalue);
                let local = self.new_local("tmp".to_string(), temp_ty);
                self.body.blocks[self.current_block]
                    .instructions
                    .push(Instruction::Assign(local, rvalue));
                Operand::Move(local)
            }
        }
    }

    fn operand_type(&self, operand: &Operand) -> Type {
        match operand {
            Operand::Copy(local) | Operand::Move(local) => self
                .body
                .locals
                .get(local.0)
                .map(|slot| slot.ty.clone())
                .unwrap_or(Type::Error),
            Operand::Constant(constant) => match constant {
                Constant::Int(_) => Type::Prim(PrimType::I32),
                Constant::Float(_) => Type::Prim(PrimType::F64),
                Constant::Bool(_) => Type::Prim(PrimType::Bool),
                Constant::Str(_) | Constant::Bytes(_) => Type::Prim(PrimType::Str),
                Constant::Nil => Type::Prim(PrimType::Void),
            },
        }
    }

    fn infer_rvalue_type(&self, rvalue: &Rvalue) -> Type {
        match rvalue {
            Rvalue::Use(op) => self.operand_type(op),
            Rvalue::Unary(op, inner) => match op {
                UnOp::Not | UnOp::Neg => self.operand_type(inner),
            },
            Rvalue::Binary(op, lhs, rhs) => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    Type::Prim(PrimType::Bool)
                }
                BinOp::Add
                | BinOp::Sub
                | BinOp::Mul
                | BinOp::Div
                | BinOp::Rem
                | BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::BitXor
                | BinOp::Shl
                | BinOp::Shr => {
                    let left_ty = self.operand_type(lhs);
                    let right_ty = self.operand_type(rhs);
                    let promoted = Self::promote_binary_types(left_ty, right_ty);
                    if matches!(promoted, Type::Error) {
                        Type::Prim(PrimType::I32)
                    } else {
                        promoted
                    }
                }
            },
            Rvalue::Cast(_, ty) => ty.clone(),
            Rvalue::Array(ops) => Type::Slice(Box::new(
                ops.first()
                    .map(|op| self.operand_type(op))
                    .unwrap_or(Type::Prim(PrimType::I64)),
            )),
            Rvalue::Ref(_, _) => Type::Pointer(
                Box::new(Type::Prim(PrimType::I8)),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
        }
    }

    fn substitute_result_expr(&self, expr: &HirExpr, result_expr: &HirExpr) -> HirExpr {
        match expr {
            HirExpr::Ident(name, _, _, _) if name == "result" => result_expr.clone(),
            HirExpr::Binary(op, lhs, rhs, ty) => HirExpr::Binary(
                op.clone(),
                Box::new(self.substitute_result_expr(lhs, result_expr)),
                Box::new(self.substitute_result_expr(rhs, result_expr)),
                ty.clone(),
            ),
            HirExpr::Unary(op, inner, ty) => HirExpr::Unary(
                op.clone(),
                Box::new(self.substitute_result_expr(inner, result_expr)),
                ty.clone(),
            ),
            HirExpr::Call(callee, args, requires, ret_ty) => HirExpr::Call(
                Box::new(self.substitute_result_expr(callee, result_expr)),
                args.iter()
                    .map(|a| self.substitute_result_expr(a, result_expr))
                    .collect(),
                requires
                    .iter()
                    .map(|r| self.substitute_result_expr(r, result_expr))
                    .collect(),
                ret_ty.clone(),
            ),
            _ => expr.clone(),
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_hir::*;
    use izel_span::Span;

    #[test]
    fn test_lower_ssa_let() {
        let forge = HirForge {
            name: "main".into(),
            name_span: Span::dummy(),
            def_id: DefId(0),
            params: vec![],
            ret_type: Type::Error,
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "x".into(),
                    def_id: DefId(10),
                    ty: Type::Error,
                    init: Some(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
                    span: Span::dummy(),
                }],
                expr: None,
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };
        let mut lowerer = MirLowerer::new();
        let mir = lowerer.lower_forge(&forge);
        let x_local = mir
            .locals
            .iter()
            .find(|l| l.name == "x")
            .expect("x local should be created");
        assert_eq!(x_local.ty, Type::Prim(PrimType::I32));
    }

    #[test]
    fn test_let_fallback_type_infers_str_from_call_return_type() {
        let forge = HirForge {
            name: "main".into(),
            name_span: Span::dummy(),
            def_id: DefId(0),
            params: vec![],
            ret_type: Type::Error,
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "msg".into(),
                    def_id: DefId(11),
                    ty: Type::Error,
                    init: Some(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "to_str".to_string(),
                            DefId(12),
                            Type::Error,
                            Span::dummy(),
                        )),
                        vec![HirExpr::Literal(izel_parser::ast::Literal::Int(7))],
                        vec![],
                        Type::Prim(PrimType::Str),
                    )),
                    span: Span::dummy(),
                }],
                expr: None,
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };

        let mut lowerer = MirLowerer::new();
        let mir = lowerer.lower_forge(&forge);
        let msg_local = mir
            .locals
            .iter()
            .find(|l| l.name == "msg")
            .expect("msg local should be created");
        assert_eq!(msg_local.ty, Type::Prim(PrimType::Str));
    }

    #[test]
    fn test_tco() {
        let x_def = DefId(10);
        let forge = HirForge {
            name: "fact".into(),
            name_span: Span::dummy(),
            def_id: DefId(0),
            params: vec![HirParam {
                name: "n".into(),
                def_id: x_def,
                ty: Type::Error,
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            }],
            ret_type: Type::Error,
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Return(Some(Box::new(HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "fact".to_string(),
                        DefId(0),
                        Type::Error,
                        Span::dummy(),
                    )),
                    vec![HirExpr::Literal(izel_parser::ast::Literal::Int(0))],
                    vec![],
                    Type::Error,
                )))))),
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };

        let mut lowerer = MirLowerer::new();
        let mir = lowerer.lower_forge(&forge);

        // Check for back-edge to header
        let mut has_back_edge = false;
        for edge in mir.blocks.edge_indices() {
            let (u, v) = mir.blocks.edge_endpoints(edge).unwrap();
            // Header is index 1.
            if v.index() == 1 && u.index() >= 1 {
                has_back_edge = true;
            }
        }
        assert!(has_back_edge);
    }

    #[test]
    fn test_contract_assertion_emission() {
        let mut lowerer = MirLowerer::new();
        lowerer.check_contracts = true;
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);

        // 1. Build a call to 'f(n)' with @requires(n > 0)
        let n_id = DefId(10);
        let n_expr = HirExpr::Ident(
            "n".to_string(),
            n_id,
            i32_ty.clone(),
            izel_span::Span::dummy(),
        );

        let requires = vec![HirExpr::Binary(
            izel_parser::ast::BinaryOp::Gt,
            Box::new(n_expr.clone()),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(0))),
            Type::Prim(PrimType::Bool),
        )];

        let callee = Box::new(HirExpr::Ident(
            "f".to_string(),
            DefId(20),
            Type::Error,
            izel_span::Span::dummy(),
        ));
        let call_expr = HirExpr::Call(callee, vec![n_expr], requires, i32_ty.clone());

        // 2. Lower the call
        lowerer.lower_expr(&call_expr);

        // 3. Verify that the MIR contains an Assert instruction
        let mir = &lowerer.body;
        let mut found_assert = false;
        for node in mir.blocks.node_indices() {
            for inst in &mir.blocks[node].instructions {
                found_assert |=
                    matches!(inst, Instruction::Assert(_, msg) if msg == "precondition violation");
            }
        }
        assert!(found_assert);
    }

    #[test]
    fn test_witness_typed_call_skips_runtime_assertions() {
        let mut lowerer = MirLowerer::new();
        lowerer.check_contracts = true;
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);
        let nz_ty = Type::BuiltinWitness(
            izel_typeck::type_system::BuiltinWitness::NonZero,
            Box::new(i32_ty.clone()),
        );

        // Simulate calling divide(a: i32, b: NonZero<i32>) where proof is
        // encoded in the type and no @requires runtime assertion is needed.
        let callee = Box::new(HirExpr::Ident(
            "divide".to_string(),
            DefId(30),
            Type::Error,
            izel_span::Span::dummy(),
        ));

        let a_expr = HirExpr::Literal(izel_parser::ast::Literal::Int(42));
        let b_expr = HirExpr::Ident("nz".to_string(), DefId(31), nz_ty, izel_span::Span::dummy());

        let call_expr = HirExpr::Call(callee, vec![a_expr, b_expr], vec![], i32_ty);
        lowerer.lower_expr(&call_expr);

        let mir = &lowerer.body;
        let found_assert = mir
            .blocks
            .node_indices()
            .flat_map(|node| mir.blocks[node].instructions.iter())
            .any(|inst| matches!(inst, Instruction::Assert(_, _)));

        assert!(!found_assert);
    }

    #[test]
    fn test_contract_assertions_disabled_by_default() {
        let mut lowerer = MirLowerer::new();
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);

        let n_id = DefId(10);
        let n_expr = HirExpr::Ident(
            "n".to_string(),
            n_id,
            i32_ty.clone(),
            izel_span::Span::dummy(),
        );
        let requires = vec![HirExpr::Binary(
            izel_parser::ast::BinaryOp::Gt,
            Box::new(n_expr.clone()),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(0))),
            Type::Prim(PrimType::Bool),
        )];
        let callee = Box::new(HirExpr::Ident(
            "f".to_string(),
            DefId(20),
            Type::Error,
            izel_span::Span::dummy(),
        ));
        let call_expr = HirExpr::Call(callee, vec![n_expr], requires, i32_ty);

        lowerer.lower_expr(&call_expr);

        let found_assert = lowerer
            .body
            .blocks
            .node_indices()
            .flat_map(|node| lowerer.body.blocks[node].instructions.iter())
            .any(|inst| matches!(inst, Instruction::Assert(_, _)));
        assert!(!found_assert);
    }

    #[test]
    fn test_postcondition_assertion_emission() {
        let mut lowerer = MirLowerer::new();
        lowerer.check_contracts = true;

        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);
        let ensure = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Gt,
            Box::new(HirExpr::Ident(
                "result".to_string(),
                DefId(1000),
                i32_ty.clone(),
                izel_span::Span::dummy(),
            )),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(0))),
            Type::Prim(PrimType::Bool),
        );

        let forge = HirForge {
            name: "ensured".into(),
            name_span: Span::dummy(),
            def_id: DefId(0),
            params: vec![],
            ret_type: i32_ty,
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Return(Some(Box::new(HirExpr::Literal(
                    izel_parser::ast::Literal::Int(1),
                )))))),
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![ensure],
            span: Span::dummy(),
        };

        let mir = lowerer.lower_forge(&forge);
        let mut found_post_assert = false;
        for node in mir.blocks.node_indices() {
            for inst in &mir.blocks[node].instructions {
                found_post_assert |=
                    matches!(inst, Instruction::Assert(_, msg) if msg == "postcondition violation");
            }
        }

        assert!(found_post_assert);
    }

    #[test]
    fn test_unary_ref_lowers_to_rvalue_ref_without_neg() {
        let mut lowerer = MirLowerer::new();
        let forge = HirForge {
            def_id: DefId(10),
            name: "main".to_string(),
            name_span: izel_span::Span::dummy(),
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            requires: vec![],
            ensures: vec![],
            body: Some(HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "r".to_string(),
                    def_id: DefId(11),
                    ty: Type::Error,
                    init: Some(HirExpr::Unary(
                        UnaryOp::Ref(false),
                        Box::new(HirExpr::Literal(izel_parser::ast::Literal::Str(
                            "hello".to_string(),
                        ))),
                        Type::Error,
                    )),
                    span: izel_span::Span::dummy(),
                }],
                expr: None,
                span: izel_span::Span::dummy(),
            }),
            attributes: vec![],
            span: izel_span::Span::dummy(),
        };
        let body = lowerer.lower_forge(&forge);
        let has_ref = body.blocks.node_weights().any(|bb| {
            bb.instructions
                .iter()
                .any(|inst| matches!(inst, Instruction::Assign(_, Rvalue::Ref(_, false))))
        });
        assert!(has_ref, "expected &\"hello\" to lower to Rvalue::Ref");
    }

    #[test]
    fn test_zone_lowering() {
        let mut lowerer = MirLowerer::new();
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);

        let body = HirBlock {
            stmts: vec![],
            expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                42,
            )))),
            span: izel_span::Span::dummy(),
        };

        let zone_expr = HirExpr::Zone {
            name: "temp_arena".to_string(),
            body,
            ty: i32_ty.clone(),
        };

        lowerer.lower_expr(&zone_expr);

        let mir = &lowerer.body;
        let mut found_enter = false;
        let mut found_exit = false;

        for node in mir.blocks.node_indices() {
            for inst in &mir.blocks[node].instructions {
                found_enter |= matches!(inst, Instruction::ZoneEnter(name) if name == "temp_arena");
                found_exit |= matches!(inst, Instruction::ZoneExit(name) if name == "temp_arena");
            }
        }

        assert!(found_enter);
        assert!(found_exit);

        lowerer.active_zones.push("typed_zone".to_string());
        let zlocal = lowerer.resolve_ident_local(
            "typed_zone",
            DefId(999),
            &Type::Prim(PrimType::ZoneAllocator),
        );
        assert_eq!(lowerer.body.locals[zlocal.0].name, "typed_zone");
        lowerer.active_zones.pop();
    }

    #[test]
    fn test_lower_stmt_and_expr_cover_additional_branches() {
        let mut lowerer = MirLowerer::default();
        let i32_ty = Type::Prim(PrimType::I32);

        lowerer.lower_stmt(&HirStmt::Assign {
            def_id: DefId(700),
            expr: HirExpr::Literal(izel_parser::ast::Literal::Int(5)),
            span: Span::dummy(),
        });

        lowerer.lower_stmt(&HirStmt::Expr(HirExpr::Unary(
            UnaryOp::BitNot,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            i32_ty.clone(),
        )));

        let _ = lowerer.lower_expr(&HirExpr::Literal(izel_parser::ast::Literal::Float(1.5)));
        let _ = lowerer.lower_expr(&HirExpr::Literal(izel_parser::ast::Literal::Bool(true)));
        let _ = lowerer.lower_expr(&HirExpr::Literal(izel_parser::ast::Literal::Str(
            "s".to_string(),
        )));
        let _ = lowerer.lower_expr(&HirExpr::Literal(izel_parser::ast::Literal::Nil));

        let binary_ops = vec![
            BinaryOp::Add,
            BinaryOp::Sub,
            BinaryOp::Mul,
            BinaryOp::Div,
            BinaryOp::Eq,
            BinaryOp::Ne,
            BinaryOp::Lt,
            BinaryOp::Le,
            BinaryOp::Ge,
            BinaryOp::And,
            BinaryOp::Pipeline,
        ];
        for op in binary_ops {
            let _ = lowerer.lower_expr(&HirExpr::Binary(
                op,
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
                i32_ty.clone(),
            ));
        }

        let _ = lowerer.lower_expr(&HirExpr::Unary(
            UnaryOp::Neg,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
            i32_ty.clone(),
        ));
        let _ = lowerer.lower_expr(&HirExpr::Unary(
            UnaryOp::Not,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(false))),
            Type::Prim(PrimType::Bool),
        ));

        lowerer.check_contracts = true;
        let void_call = HirExpr::Call(
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(0))),
            vec![HirExpr::Literal(izel_parser::ast::Literal::Int(3))],
            vec![HirExpr::Literal(izel_parser::ast::Literal::Bool(true))],
            Type::Prim(PrimType::Void),
        );
        let _ = lowerer.lower_expr(&void_call);

        let ret_none = HirExpr::Return(None);
        let _ = lowerer.lower_expr(&ret_none);

        lowerer.body.blocks[lowerer.current_block].terminator = None;
        let given_expr = HirExpr::Given {
            cond: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
            then_block: HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Literal(
                    izel_parser::ast::Literal::Int(1),
                ))],
                expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    2,
                )))),
                span: Span::dummy(),
            },
            else_expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                3,
            )))),
            ty: i32_ty.clone(),
        };
        let _ = lowerer.lower_expr(&given_expr);

        let while_expr = HirExpr::While {
            cond: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
            body: HirBlock {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            },
        };
        let _ = lowerer.lower_expr(&while_expr);

        let mut found_void_call = false;
        for node in lowerer.body.blocks.node_indices() {
            for inst in &lowerer.body.blocks[node].instructions {
                found_void_call |=
                    matches!(inst, Instruction::Call(None, callee, _) if callee == "unknown");
            }
        }
        assert!(found_void_call);
    }

    #[test]
    fn test_substitute_result_expr_covers_unary_and_call_paths() {
        let lowerer = MirLowerer::new();
        let i32_ty = Type::Prim(PrimType::I32);

        let source = HirExpr::Call(
            Box::new(HirExpr::Unary(
                UnaryOp::Neg,
                Box::new(HirExpr::Ident(
                    "result".to_string(),
                    DefId(1),
                    i32_ty.clone(),
                    Span::dummy(),
                )),
                i32_ty.clone(),
            )),
            vec![HirExpr::Ident(
                "result".to_string(),
                DefId(2),
                i32_ty.clone(),
                Span::dummy(),
            )],
            vec![HirExpr::Ident(
                "result".to_string(),
                DefId(3),
                i32_ty.clone(),
                Span::dummy(),
            )],
            i32_ty.clone(),
        );

        let substituted = lowerer.substitute_result_expr(
            &source,
            &HirExpr::Literal(izel_parser::ast::Literal::Int(9)),
        );

        assert!(matches!(
            substituted,
            HirExpr::Call(ref callee, ref args, ref requires, _)
                if matches!(callee.as_ref(), HirExpr::Unary(_, _, _))
                    && args.len() == 1
                    && requires.len() == 1
        ));
    }

    #[test]
    fn test_lower_loop_break_and_next() {
        let mut lowerer = MirLowerer::new();

        // Outside a loop, Break and Next are no-ops on terminators.
        let _ = lowerer.lower_expr(&HirExpr::Break);
        let _ = lowerer.lower_expr(&HirExpr::Next);

        // Infinite loop that falls through back to its body block.
        let fallthrough_loop = HirExpr::Loop {
            body: HirBlock {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            },
        };
        let _ = lowerer.lower_expr(&fallthrough_loop);

        // Loop with explicit break exits to exit_id without overwriting terminator.
        let breaking_loop = HirExpr::Loop {
            body: HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Break)],
                expr: None,
                span: Span::dummy(),
            },
        };
        let _ = lowerer.lower_expr(&breaking_loop);

        // While loop with next jumps back to cond_id.
        let next_while = HirExpr::While {
            cond: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
            body: HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Next)],
                expr: None,
                span: Span::dummy(),
            },
        };
        let _ = lowerer.lower_expr(&next_while);

        // Each loop with fallthrough and break/next support.
        let fallthrough_each = HirExpr::Each {
            var: "x".to_string(),
            iter: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(3))),
            body: HirBlock {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            },
        };
        let _ = lowerer.lower_expr(&fallthrough_each);

        let breaking_each = HirExpr::Each {
            var: "y".to_string(),
            iter: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Nil)),
            body: HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Break)],
                expr: None,
                span: Span::dummy(),
            },
        };
        let _ = lowerer.lower_expr(&breaking_each);

        assert!(lowerer.body.blocks.node_count() >= 13);
        assert!(lowerer.body.locals.iter().any(|l| l.name == "x"));
        assert!(lowerer.body.locals.iter().any(|l| l.name == "y"));
    }

    #[test]
    fn test_divide_emits_nonzero_contract_assertion_for_raw_bypass() {
        let mut lowerer = MirLowerer::new();
        lowerer.check_contracts = true;
        let i32_ty = Type::Prim(PrimType::I32);

        let call = HirExpr::Call(
            Box::new(HirExpr::Ident(
                "divide".to_string(),
                DefId(1),
                i32_ty.clone(),
                Span::dummy(),
            )),
            vec![
                HirExpr::Literal(izel_parser::ast::Literal::Int(10)),
                HirExpr::Literal(izel_parser::ast::Literal::Int(0)),
            ],
            vec![],
            i32_ty,
        );
        let _ = lowerer.lower_expr(&call);

        let block = &lowerer.body.blocks[lowerer.current_block];
        assert!(block.instructions.iter().any(|instr| matches!(
            instr,
            Instruction::Assert(_, msg)
                if msg.contains("division by zero: NonZero<i32> invariant violated")
        )));
    }

    #[test]
    fn test_lower_remaining_expr_and_type_inference_edges() {
        let mut lowerer = MirLowerer::new();
        lowerer.forge_name = "tco_fn".to_string();
        lowerer.param_defs = vec![DefId(1), DefId(2)];
        let p1 = lowerer.new_local("p1".to_string(), Type::Prim(PrimType::I32));
        let p2 = lowerer.new_local("p2".to_string(), Type::Prim(PrimType::I32));
        lowerer.write_variable(DefId(1), p1);
        lowerer.write_variable(DefId(2), p2);

        // Let without initializer
        lowerer.lower_stmt(&HirStmt::Let {
            def_id: DefId(3),
            name: "uninit".to_string(),
            ty: Type::Prim(PrimType::I32),
            init: None,
            span: izel_span::Span::dummy(),
        });

        // UnaryOp::Deref
        let deref = HirExpr::Unary(
            UnaryOp::Deref,
            Box::new(HirExpr::Ident(
                "p1".to_string(),
                DefId(1),
                Type::Prim(PrimType::I32),
                izel_span::Span::dummy(),
            )),
            Type::Prim(PrimType::I32),
        );
        let _ = lowerer.lower_expr(&deref);

        // infer_expr_type variants
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Literal(izel_parser::ast::Literal::Float(1.5))),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
            Type::Prim(PrimType::Bool)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Literal(izel_parser::ast::Literal::Str(
                "a".into()
            ))),
            Type::Prim(PrimType::Str)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Add,
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
                Type::Prim(PrimType::I64),
            )),
            Type::Prim(PrimType::I64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Unary(
                UnaryOp::Neg,
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
                Type::Prim(PrimType::I32),
            )),
            Type::Prim(PrimType::I32)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Given {
                cond: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: izel_span::Span::dummy()
                },
                else_expr: None,
                ty: Type::Prim(PrimType::Bool),
            }),
            Type::Prim(PrimType::Bool)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Zone {
                name: "z".into(),
                body: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: izel_span::Span::dummy()
                },
                ty: Type::Prim(PrimType::Void),
            }),
            Type::Prim(PrimType::Void)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Return(None)),
            Type::Prim(PrimType::Void)
        );

        // operand_type & infer_rvalue_type variants
        assert_eq!(
            lowerer.operand_type(&Operand::Constant(Constant::Float(1.0))),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.operand_type(&Operand::Constant(Constant::Bool(false))),
            Type::Prim(PrimType::Bool)
        );
        assert_eq!(
            lowerer.operand_type(&Operand::Constant(Constant::Str("x".into()))),
            Type::Prim(PrimType::Str)
        );
        assert_eq!(
            lowerer.infer_rvalue_type(&Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Type::Prim(PrimType::I32)
        );
        assert_eq!(
            lowerer.infer_rvalue_type(&Rvalue::Unary(
                UnOp::Not,
                Operand::Constant(Constant::Bool(true))
            )),
            Type::Prim(PrimType::Bool)
        );
        assert_eq!(
            lowerer.infer_rvalue_type(&Rvalue::Unary(
                UnOp::Not,
                Operand::Constant(Constant::Int(1))
            )),
            Type::Prim(PrimType::I32)
        );
        assert_eq!(
            lowerer.infer_rvalue_type(&Rvalue::Unary(
                UnOp::Neg,
                Operand::Constant(Constant::Float(2.0))
            )),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_rvalue_type(&Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Float(1.0)),
                Operand::Constant(Constant::Int(2)),
            )),
            Type::Prim(PrimType::F64)
        );
        let err_local = lowerer.new_local("err".into(), Type::Error);
        assert_eq!(
            lowerer.infer_rvalue_type(&Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(err_local),
                Operand::Constant(Constant::Int(2)),
            )),
            Type::Prim(PrimType::I32)
        );

        // Given with else_expr that terminates via Return
        let given_ret = HirExpr::Given {
            cond: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
            then_block: HirBlock {
                stmts: vec![],
                expr: None,
                span: izel_span::Span::dummy(),
            },
            else_expr: Some(Box::new(HirExpr::Return(None))),
            ty: Type::Prim(PrimType::Void),
        };
        let _ = lowerer.lower_expr(&given_ret);

        // TCO tail call with fewer args than param_defs
        let tco_short = HirExpr::Return(Some(Box::new(HirExpr::Call(
            Box::new(HirExpr::Ident(
                "tco_fn".into(),
                DefId(99),
                Type::Error,
                izel_span::Span::dummy(),
            )),
            vec![HirExpr::Literal(izel_parser::ast::Literal::Int(1))],
            vec![],
            Type::Prim(PrimType::I32),
        ))));
        let _ = lowerer.lower_expr(&tco_short);
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Literal(izel_parser::ast::Literal::Nil)),
            Type::Prim(PrimType::Void)
        );
        assert_eq!(lowerer.infer_expr_type(&HirExpr::Break), Type::Error);
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Ident(
                "x".into(),
                DefId(1),
                Type::Prim(PrimType::I32),
                izel_span::Span::dummy(),
            )),
            Type::Prim(PrimType::I32)
        );

        let block_expr = HirExpr::Block {
            block: HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    7,
                )))),
                span: izel_span::Span::dummy(),
            },
            ty: Type::Prim(PrimType::I32),
        };
        assert_eq!(
            lowerer.infer_expr_type(&block_expr),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&block_expr);

        let empty_branch = HirExpr::Branch {
            target: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            arms: vec![],
            ty: Type::Prim(PrimType::I32),
        };
        assert_eq!(
            lowerer.infer_expr_type(&empty_branch),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&empty_branch);

        let populated_branch = HirExpr::Branch {
            target: Box::new(HirExpr::Ident(
                "x".to_string(),
                DefId(90),
                Type::Prim(PrimType::I32),
                izel_span::Span::dummy(),
            )),
            arms: vec![
                HirArm {
                    pattern: izel_parser::ast::Pattern::Ident(
                        "a".to_string(),
                        false,
                        izel_span::Span::dummy(),
                    ),
                    bindings: vec![("a".to_string(), DefId(91), Type::Prim(PrimType::I32))],
                    guard: Some(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
                    body: HirExpr::Literal(izel_parser::ast::Literal::Int(10)),
                },
                HirArm {
                    pattern: izel_parser::ast::Pattern::Wildcard,
                    bindings: vec![],
                    guard: None,
                    body: HirExpr::Literal(izel_parser::ast::Literal::Int(20)),
                },
            ],
            ty: Type::Prim(PrimType::I32),
        };
        let _ = lowerer.lower_expr(&populated_branch);

        let raw_expr = HirExpr::Raw(
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(5))),
            Type::Prim(PrimType::I32),
        );
        assert_eq!(
            lowerer.infer_expr_type(&raw_expr),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&raw_expr);

        let tide_expr = HirExpr::Tide(
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(6))),
            Type::Prim(PrimType::I32),
        );
        assert_eq!(
            lowerer.infer_expr_type(&tide_expr),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&tide_expr);

        let bind_expr = HirExpr::Bind {
            params: vec!["p".to_string()],
            body: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(8))),
            ty: Type::Prim(PrimType::I32),
        };
        assert_eq!(
            lowerer.infer_expr_type(&bind_expr),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&bind_expr);

        let cascade_expr = HirExpr::Cascade {
            expr: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(9))),
            context: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Str(
                "ctx".to_string(),
            )))),
            ty: Type::Prim(PrimType::I32),
        };
        assert_eq!(
            lowerer.infer_expr_type(&cascade_expr),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&cascade_expr);

        let seek_expr = HirExpr::Seek {
            body: HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    1,
                )))),
                span: izel_span::Span::dummy(),
            },
            catch_var: Some("err".to_string()),
            catch_body: Some(HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    0,
                )))),
                span: izel_span::Span::dummy(),
            }),
            ty: Type::Prim(PrimType::I32),
        };
        assert_eq!(
            lowerer.infer_expr_type(&seek_expr),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&seek_expr);

        let cascade_no_ctx = HirExpr::Cascade {
            expr: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(9))),
            context: None,
            ty: Type::Prim(PrimType::I32),
        };
        let _ = lowerer.lower_expr(&cascade_no_ctx);

        let seek_no_catch = HirExpr::Seek {
            body: HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    1,
                )))),
                span: izel_span::Span::dummy(),
            },
            catch_var: None,
            catch_body: None,
            ty: Type::Prim(PrimType::I32),
        };
        let _ = lowerer.lower_expr(&seek_no_catch);

        let seek_catch_returns = HirExpr::Seek {
            body: HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    1,
                )))),
                span: izel_span::Span::dummy(),
            },
            catch_var: None,
            catch_body: Some(HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Return(None))],
                expr: None,
                span: izel_span::Span::dummy(),
            }),
            ty: Type::Prim(PrimType::I32),
        };
        let _ = lowerer.lower_expr(&seek_catch_returns);

        let witness_expr = HirExpr::WitnessNew(
            izel_parser::ast::GenericArg::Type(izel_parser::ast::Type::Prim("i32".to_string())),
            Type::Prim(PrimType::I32),
        );
        assert_eq!(
            lowerer.infer_expr_type(&witness_expr),
            Type::Prim(PrimType::I32)
        );
        let _ = lowerer.lower_expr(&witness_expr);
    }

    #[test]
    fn test_promote_binary_types_widens_lhs_i32_literal_with_rhs_i64() {
        use izel_typeck::type_system::PrimType;
        assert_eq!(
            MirLowerer::promote_binary_types(Type::Prim(PrimType::I32), Type::Prim(PrimType::I64)),
            Type::Prim(PrimType::I64)
        );
        assert_eq!(
            MirLowerer::promote_binary_types(Type::Prim(PrimType::I32), Type::Prim(PrimType::F64)),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            MirLowerer::promote_binary_types(Type::Prim(PrimType::I32), Type::Prim(PrimType::F32)),
            Type::Prim(PrimType::F32)
        );
    }

    #[test]
    fn test_infer_expr_type_propagates_i64_through_ident_binary_and_unary() {
        let one_def = DefId(501);
        let shifted_def = DefId(502);
        let neg_def = DefId(503);
        let forge = HirForge {
            name: "wide_math".into(),
            name_span: Span::dummy(),
            def_id: DefId(500),
            params: vec![],
            ret_type: Type::Prim(PrimType::I64),
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "one".into(),
                        def_id: one_def,
                        ty: Type::Prim(PrimType::I64),
                        init: Some(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
                        span: Span::dummy(),
                    },
                    HirStmt::Let {
                        name: "shifted".into(),
                        def_id: shifted_def,
                        ty: Type::Error,
                        init: Some(HirExpr::Binary(
                            BinaryOp::Shl,
                            Box::new(HirExpr::Ident(
                                "one".into(),
                                one_def,
                                Type::Error,
                                Span::dummy(),
                            )),
                            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(40))),
                            Type::Error,
                        )),
                        span: Span::dummy(),
                    },
                    HirStmt::Let {
                        name: "neg".into(),
                        def_id: neg_def,
                        ty: Type::Error,
                        init: Some(HirExpr::Unary(
                            UnaryOp::Neg,
                            Box::new(HirExpr::Ident(
                                "shifted".into(),
                                shifted_def,
                                Type::Error,
                                Span::dummy(),
                            )),
                            Type::Error,
                        )),
                        span: Span::dummy(),
                    },
                ],
                expr: None,
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };

        let mut lowerer = MirLowerer::new();
        let mir = lowerer.lower_forge(&forge);
        let shifted_local = mir
            .locals
            .iter()
            .find(|l| l.name == "shifted")
            .expect("shifted local");
        let neg_local = mir
            .locals
            .iter()
            .find(|l| l.name == "neg")
            .expect("neg local");
        assert_eq!(shifted_local.ty, Type::Prim(PrimType::I64));
        assert_eq!(neg_local.ty, Type::Prim(PrimType::I64));
    }

    #[test]
    fn test_v0292_mir_lower_copyable_promote_assign_target_and_ref() {
        use izel_hir::{HirExpr, HirStmt};
        use izel_resolve::DefId;
        use izel_span::Span;
        use izel_typeck::type_system::{Lifetime, PrimType, Type};

        // is_type_copyable arms
        assert!(MirLowerer::is_type_copyable(&Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            Lifetime::Static
        )));
        assert!(!MirLowerer::is_type_copyable(&Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            true,
            Lifetime::Static
        )));
        assert!(MirLowerer::is_type_copyable(&Type::Optional(Box::new(
            Type::Prim(PrimType::I32)
        ))));
        assert!(MirLowerer::is_type_copyable(&Type::Error));
        assert!(!MirLowerer::is_type_copyable(&Type::Adt(DefId(99))));

        // promote_binary_types all int ranks + error fallback
        assert_eq!(
            MirLowerer::promote_binary_types(Type::Prim(PrimType::I8), Type::Prim(PrimType::I16)),
            Type::Prim(PrimType::I16)
        );
        assert_eq!(
            MirLowerer::promote_binary_types(Type::Prim(PrimType::I16), Type::Prim(PrimType::I32)),
            Type::Prim(PrimType::I32)
        );
        assert_eq!(
            MirLowerer::promote_binary_types(Type::Prim(PrimType::I64), Type::Prim(PrimType::I128)),
            Type::Prim(PrimType::I128)
        );

        // Lower AssignTarget (shape_set + fallback) and Unary Ref
        let sp = Span::dummy();
        let mut lowerer = MirLowerer::new();
        let x_id = DefId(10);
        let x_local = lowerer.new_local("x".into(), Type::Prim(PrimType::I64));
        lowerer.write_variable(x_id, x_local);

        let shape_target = HirExpr::Call(
            Box::new(HirExpr::Ident(
                "__izel_shape_get_field".into(),
                DefId(1),
                Type::Error,
                sp,
            )),
            vec![
                HirExpr::Ident("x".into(), x_id, Type::Prim(PrimType::I64), sp),
                HirExpr::Literal(izel_parser::ast::Literal::Int(0)),
            ],
            vec![],
            Type::Prim(PrimType::I64),
        );
        lowerer.lower_stmt(&HirStmt::AssignTarget {
            target: shape_target,
            expr: HirExpr::Literal(izel_parser::ast::Literal::Int(42)),
            span: sp,
        });
        lowerer.lower_stmt(&HirStmt::AssignTarget {
            target: HirExpr::Ident("x".into(), x_id, Type::Prim(PrimType::I64), sp),
            expr: HirExpr::Unary(
                izel_parser::ast::UnaryOp::Ref(false),
                Box::new(HirExpr::Ident(
                    "x".into(),
                    x_id,
                    Type::Prim(PrimType::I64),
                    sp,
                )),
                Type::Pointer(Box::new(Type::Prim(PrimType::I64)), false, Lifetime::Static),
            ),
            span: sp,
        });
        assert!(!lowerer.body.blocks[lowerer.current_block]
            .instructions
            .is_empty());
    }

    #[test]
    fn test_v0292_mir_lower_bind_param_and_rvalue_ref_type() {
        let mut lowerer = MirLowerer::new();
        lowerer.active_bind_params.push("bp".to_string());
        let loc =
            lowerer.resolve_ident_local("bp", izel_resolve::DefId(900), &Type::Prim(PrimType::I32));
        assert!(loc.0 < lowerer.body.locals.len());

        let ref_ty = lowerer.infer_rvalue_type(&Rvalue::Ref(loc, false));
        assert!(matches!(ref_ty, Type::Pointer(_, false, _)));
    }

    #[test]
    fn test_v0292_mir_lower_move_early_return_zone_error_and_diverging_branches() {
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(0),
            izel_span::SourceId(0),
        );
        let mut lowerer = MirLowerer::new();

        // 1. active_zones with Type::Error -> ZoneAllocator (L135)
        lowerer.active_zones.push("z0".to_string());
        let zloc = lowerer.resolve_ident_local("z0", izel_resolve::DefId(901), &Type::Error);
        assert_eq!(
            lowerer.body.locals[zloc.0].ty,
            Type::Prim(PrimType::ZoneAllocator)
        );

        // 2. Non-copyable Ident (&mut i64) -> Operand::Move (L372)
        let non_copy_ty = Type::Pointer(
            Box::new(Type::Prim(PrimType::I64)),
            true,
            izel_typeck::type_system::Lifetime::Static,
        );
        let nc_id = izel_resolve::DefId(902);
        let nc_loc = lowerer.new_local("nc".into(), non_copy_ty.clone());
        lowerer.write_variable(nc_id, nc_loc);
        let rv = lowerer.lower_expr(&HirExpr::Ident("nc".into(), nc_id, non_copy_ty, sp));
        assert!(matches!(rv, Rvalue::Use(Operand::Move(_))));

        // 3. lower_block with statement after early return (L173)
        let mut l2 = MirLowerer::new();
        let blk = HirBlock {
            stmts: vec![
                HirStmt::Expr(HirExpr::Return(None)),
                HirStmt::Expr(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            ],
            expr: None,
            span: sp,
        };
        let rv2 = l2.lower_block(&blk);
        assert!(matches!(
            rv2,
            Rvalue::Use(Operand::Constant(Constant::Bool(false)))
        ));

        // 4. Given where both branches return early -> L809
        let mut l3 = MirLowerer::new();
        let ret_blk = HirBlock {
            stmts: vec![HirStmt::Expr(HirExpr::Return(None))],
            expr: None,
            span: sp,
        };
        let rv3 = l3.lower_expr(&HirExpr::Given {
            cond: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
            then_block: ret_blk.clone(),
            else_expr: Some(Box::new(HirExpr::Block {
                block: ret_blk,
                ty: Type::Prim(PrimType::Void),
            })),
            ty: Type::Prim(PrimType::Void),
        });
        let _ = rv3;
    }

    #[test]
    fn test_v0302_mir_lower_remaining_branches() {
        let sp = izel_span::Span::dummy();
        let mut l = MirLowerer::new();
        l.check_contracts = true;

        // 1) resolve_ident_local finding active_each_var (L124-131)
        let each_loc = l.new_local("item".into(), Type::Prim(PrimType::I64));
        l.active_each_vars.push(("other".into(), each_loc));
        l.active_each_vars.push(("item".into(), each_loc));
        let found =
            l.resolve_ident_local("item", izel_resolve::DefId(700), &Type::Prim(PrimType::I64));
        assert_eq!(found, each_loc);

        // 2) infer_expr_type on unknown ident -> Type::Error (L303, L306) and Unary Not with Type::Error -> Bool (L334)
        let unk_ty = l.infer_expr_type(&HirExpr::Ident(
            "ghost".into(),
            izel_resolve::DefId(701),
            Type::Error,
            sp,
        ));
        assert_eq!(unk_ty, Type::Error);
        let not_ty = l.infer_expr_type(&HirExpr::Unary(
            izel_parser::ast::UnaryOp::Not,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
            Type::Error,
        ));
        assert_eq!(not_ty, Type::Prim(PrimType::Bool));

        // 3) HirStmt::Let without init for already-defined DefId (L215 false branch)
        l.lower_stmt(&HirStmt::Let {
            name: "item".into(),
            def_id: izel_resolve::DefId(700),
            ty: Type::Prim(PrimType::I64),
            init: None,
            span: sp,
        });

        // 4) HirStmt::AssignTarget with non-Ident callee and non-shape callee (L235-236 false branches)
        l.lower_stmt(&HirStmt::AssignTarget {
            target: HirExpr::Call(
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(0))),
                vec![],
                vec![],
                Type::Prim(PrimType::Void),
            ),
            expr: HirExpr::Literal(izel_parser::ast::Literal::Int(1)),
            span: sp,
        });
        l.lower_stmt(&HirStmt::AssignTarget {
            target: HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "other_fn".into(),
                    izel_resolve::DefId(702),
                    Type::Error,
                    sp,
                )),
                vec![],
                vec![],
                Type::Prim(PrimType::Void),
            ),
            expr: HirExpr::Literal(izel_parser::ast::Literal::Int(1)),
            span: sp,
        });

        // 5) Call to "divide" with < 2 args when check_contracts = true (L600 false branch)
        let _ = l.lower_expr(&HirExpr::Call(
            Box::new(HirExpr::Ident(
                "divide".into(),
                izel_resolve::DefId(703),
                Type::Error,
                sp,
            )),
            vec![HirExpr::Literal(izel_parser::ast::Literal::Int(10))],
            vec![],
            Type::Prim(PrimType::I64),
        ));

        // 6) Void-typed Branch expression (branch_res == None -> L1069, L1089, L1105-1108)
        let _ = l.lower_expr(&HirExpr::Branch {
            target: Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            arms: vec![izel_hir::HirArm {
                pattern: izel_parser::ast::Pattern::Wildcard,
                bindings: vec![],
                guard: None,
                body: HirExpr::Literal(izel_parser::ast::Literal::Int(0)),
            }],
            ty: Type::Prim(PrimType::Void),
        });

        // 7) substitute_result_expr with non-"result" Ident (L1263 false branch)
        let sub = l.substitute_result_expr(
            &HirExpr::Ident(
                "other".into(),
                izel_resolve::DefId(704),
                Type::Prim(PrimType::I64),
                sp,
            ),
            &HirExpr::Literal(izel_parser::ast::Literal::Int(9)),
        );
        assert!(matches!(sub, HirExpr::Ident(n, ..) if n == "other"));
    }

    #[test]
    fn test_v0302_mir_lower_unit_100_percent_coverage() {
        use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirParam, HirStmt};
        use izel_parser::ast::{BinaryOp, Literal, Pattern};
        use izel_resolve::DefId;
        use izel_span::Span;
        use izel_typeck::type_system::{BuiltinWitness, PrimType, Type};

        let sp = Span::dummy();

        // 1) Extern/body-less forge (L79 false)
        let extern_forge = HirForge {
            name: "ext_fn".into(),
            name_span: sp,
            def_id: DefId(800),
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: None,
            span: sp,
        };
        let mut l0 = MirLowerer::new();
        let _ = l0.lower_forge(&extern_forge);

        // 2) Non-void forge with tail expression (L82-89)
        let tail_forge = HirForge {
            name: "tail_fn".into(),
            name_span: sp,
            def_id: DefId(801),
            params: vec![HirParam {
                name: "x".into(),
                def_id: DefId(802),
                ty: Type::Prim(PrimType::I64),
                default_value: None,
                is_variadic: false,
                span: sp,
            }],
            ret_type: Type::Prim(PrimType::I64),
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: Some(HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(Literal::Int(42)))),
                span: sp,
            }),
            span: sp,
        };
        let mut l1 = MirLowerer::new();
        let _ = l1.lower_forge(&tail_forge);

        // 3) is_type_copyable for Witness & BuiltinWitness (L113)
        assert!(MirLowerer::is_type_copyable(&Type::Witness(Box::new(
            Type::Prim(PrimType::I64)
        ))));
        assert!(MirLowerer::is_type_copyable(&Type::BuiltinWitness(
            BuiltinWitness::NonZero,
            Box::new(Type::Prim(PrimType::I64)),
        )));

        let mut l = MirLowerer::new();
        l.forge_name = "self_fn".into();
        l.param_defs = vec![DefId(810)];
        let p0 = l.new_local("p0".into(), Type::Prim(PrimType::I64));
        l.write_variable(DefId(810), p0);

        // 4) resolve_ident_local with two active_each_vars where inner != ident_name (L124-127)
        let ea = l.new_local("outer_e".into(), Type::Prim(PrimType::I64));
        let eb = l.new_local("inner_e".into(), Type::Prim(PrimType::I64));
        l.active_each_vars.push(("outer_e".into(), ea));
        l.active_each_vars.push(("inner_e".into(), eb));
        let resolved = l.resolve_ident_local("outer_e", DefId(811), &Type::Prim(PrimType::I64));
        assert_eq!(resolved, ea);
        l.active_each_vars.clear();

        // 5) HirStmt::Let for already-existing DefId in self.vars (L199-200)
        l.lower_stmt(&HirStmt::Let {
            name: "p0".into(),
            def_id: DefId(810),
            ty: Type::Prim(PrimType::I64),
            init: Some(HirExpr::Literal(Literal::Int(7))),
            span: sp,
        });

        // 6) __izel_shape_get_field with wrong arity (L236 false)
        let _ = l.lower_expr(&HirExpr::Call(
            Box::new(HirExpr::Ident(
                "__izel_shape_get_field".into(),
                DefId(812),
                Type::Error,
                sp,
            )),
            vec![HirExpr::Literal(Literal::Int(0))],
            vec![],
            Type::Prim(PrimType::I64),
        ));

        // 7) promote_binary_types(I64, Error) -> lhs (L284-285) and Error+Error -> I32 (L1238)
        assert_eq!(
            MirLowerer::promote_binary_types(Type::Prim(PrimType::I64), Type::Error),
            Type::Prim(PrimType::I64)
        );
        let err_l = l.new_local("err_l".into(), Type::Error);
        let inferred = l.infer_rvalue_type(&Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(err_l),
            Operand::Copy(err_l),
        ));
        assert_eq!(inferred, Type::Prim(PrimType::I32));

        // Wave 11: hit BinaryOp::Or arm in infer_expr_type (L321)
        assert_eq!(
            l.infer_expr_type(&HirExpr::Binary(
                BinaryOp::Or,
                Box::new(HirExpr::Literal(Literal::Bool(false))),
                Box::new(HirExpr::Literal(Literal::Bool(true))),
                Type::Error,
            )),
            Type::Prim(PrimType::Bool)
        );

        // 8) BinaryOp::Or (normal + terminating RHS), BinaryOp::And (terminating RHS),
        //    and Rem, BitAnd, BitOr, BitXor, Shr (L321, L434, L448-522)
        let _ = l.lower_expr(&HirExpr::Binary(
            BinaryOp::Or,
            Box::new(HirExpr::Literal(Literal::Bool(false))),
            Box::new(HirExpr::Literal(Literal::Bool(true))),
            Type::Prim(PrimType::Bool),
        ));
        let _ = l.lower_expr(&HirExpr::Binary(
            BinaryOp::Or,
            Box::new(HirExpr::Literal(Literal::Bool(false))),
            Box::new(HirExpr::Return(None)),
            Type::Prim(PrimType::Bool),
        ));
        let _ = l.lower_expr(&HirExpr::Binary(
            BinaryOp::And,
            Box::new(HirExpr::Literal(Literal::Bool(true))),
            Box::new(HirExpr::Return(None)),
            Type::Prim(PrimType::Bool),
        ));
        for op in [
            BinaryOp::Rem,
            BinaryOp::BitAnd,
            BinaryOp::BitOr,
            BinaryOp::BitXor,
            BinaryOp::Shr,
        ] {
            let _ = l.lower_expr(&HirExpr::Binary(
                op,
                Box::new(HirExpr::Literal(Literal::Int(8))),
                Box::new(HirExpr::Literal(Literal::Int(2))),
                Type::Prim(PrimType::I64),
            ));
        }

        // 9) Return Call TCO guards: different callee, active zone, and contracts+ensures (L641-644, L681)
        let _ = l.lower_expr(&HirExpr::Return(Some(Box::new(HirExpr::Call(
            Box::new(HirExpr::Ident(
                "other_fn".into(),
                DefId(813),
                Type::Error,
                sp,
            )),
            vec![HirExpr::Literal(Literal::Int(1))],
            vec![],
            Type::Prim(PrimType::I64),
        )))));
        l.active_zones.push("z".into());
        let _ = l.lower_expr(&HirExpr::Return(Some(Box::new(HirExpr::Call(
            Box::new(HirExpr::Ident(
                "self_fn".into(),
                DefId(814),
                Type::Error,
                sp,
            )),
            vec![HirExpr::Literal(Literal::Int(1))],
            vec![],
            Type::Prim(PrimType::I64),
        )))));
        l.active_zones.clear();
        l.check_contracts = true;
        l.current_ensures = vec![HirExpr::Literal(Literal::Bool(true))];
        let _ = l.lower_expr(&HirExpr::Return(Some(Box::new(HirExpr::Call(
            Box::new(HirExpr::Ident(
                "self_fn".into(),
                DefId(814),
                Type::Error,
                sp,
            )),
            vec![HirExpr::Literal(Literal::Int(1))],
            vec![],
            Type::Prim(PrimType::I64),
        )))));
        l.check_contracts = false;
        l.current_ensures.clear();

        // 10) When without else (needs_res=false -> L742..L799) and When with Void else (L777)
        let void_call = HirExpr::Call(
            Box::new(HirExpr::Ident("noop".into(), DefId(815), Type::Error, sp)),
            vec![],
            vec![],
            Type::Prim(PrimType::Void),
        );
        let void_block = HirBlock {
            stmts: vec![],
            expr: Some(Box::new(void_call.clone())),
            span: sp,
        };
        let _ = l.lower_expr(&HirExpr::Given {
            cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
            then_block: void_block.clone(),
            else_expr: None,
            ty: Type::Prim(PrimType::Void),
        });
        let _ = l.lower_expr(&HirExpr::Given {
            cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
            then_block: void_block,
            else_expr: Some(Box::new(void_call.clone())),
            ty: Type::Prim(PrimType::Void),
        });

        // 11) Branch with Void arm body (branch_res=None -> L1060, L1080/L1084, L1096/L1099)
        //     and Branch arm with terminator (L1079 false -> L1092)
        let _ = l.lower_expr(&HirExpr::Branch {
            target: Box::new(HirExpr::Literal(Literal::Int(1))),
            arms: vec![
                HirArm {
                    pattern: Pattern::Literal(Literal::Int(1)),
                    bindings: vec![],
                    guard: None,
                    body: void_call,
                },
                HirArm {
                    pattern: Pattern::Wildcard,
                    bindings: vec![],
                    guard: None,
                    body: HirExpr::Return(None),
                },
            ],
            ty: Type::Prim(PrimType::Void),
        });
    }

    #[test]
    fn wave7_mir_lower_shape_get_field_wrong_arity() {
        use izel_hir::{HirBlock, HirExpr, HirForge, HirStmt};
        use izel_resolve::DefId;
        use izel_span::Span;
        use izel_typeck::type_system::{PrimType, Type};

        let forge = HirForge {
            name: "main".into(),
            name_span: Span::dummy(),
            def_id: DefId(99),
            params: vec![],
            ret_type: Type::Prim(PrimType::I64),
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![HirStmt::AssignTarget {
                    target: HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "__izel_shape_get_field".into(),
                            DefId(1),
                            Type::Error,
                            Span::dummy(),
                        )),
                        vec![HirExpr::Literal(izel_parser::ast::Literal::Int(1))],
                        vec![],
                        Type::Prim(PrimType::I64),
                    ),
                    expr: HirExpr::Literal(izel_parser::ast::Literal::Int(2)),
                    span: Span::dummy(),
                }],
                expr: None,
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };
        let mut lowerer = MirLowerer::new();
        let mir = lowerer.lower_forge(&forge);
        assert!(mir.blocks.node_count() > 0);
    }

    #[test]
    fn wave10_lower_give_check_contracts_no_ensures() {
        let forge = HirForge {
            name: "f".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(1),
            params: vec![],
            ret_type: Type::Prim(PrimType::I64),
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Return(Some(Box::new(
                    HirExpr::Literal(izel_parser::ast::Literal::Int(7)),
                ))))],
                expr: None,
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };
        let mut lowerer = MirLowerer::new();
        lowerer.check_contracts = true;
        let mir = lowerer.lower_forge(&forge);
        assert!(mir.blocks.node_count() > 0);
    }

    #[test]
    fn stmt_span_lo_covers_ident_expr_stmt() {
        let sp = Span::new(
            izel_span::BytePos(42),
            izel_span::BytePos(43),
            izel_span::SourceId(0),
        );
        let stmt = HirStmt::Expr(HirExpr::Ident(
            "x".into(),
            DefId(1),
            Type::Prim(PrimType::I64),
            sp,
        ));
        assert_eq!(MirLowerer::stmt_span_lo(&stmt), Some(42));
        let id = HirExpr::Ident("x".into(), DefId(1), Type::Prim(PrimType::I64), sp);
        let lit = HirExpr::Literal(izel_parser::ast::Literal::Int(1));
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Call(
                Box::new(id.clone()),
                vec![],
                vec![],
                Type::Prim(PrimType::I64)
            )),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Add,
                Box::new(lit.clone()),
                Box::new(id.clone()),
                Type::Prim(PrimType::I64)
            )),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Unary(
                izel_parser::ast::UnaryOp::Neg,
                Box::new(id.clone()),
                Type::Prim(PrimType::I64)
            )),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Given {
                cond: Box::new(id.clone()),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: sp
                },
                else_expr: None,
                ty: Type::Prim(PrimType::Void),
            }),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Branch {
                target: Box::new(id.clone()),
                arms: vec![],
                ty: Type::Prim(PrimType::Void),
            }),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Each {
                var: "i".into(),
                iter: Box::new(id.clone()),
                body: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: sp
                },
            }),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Return(Some(Box::new(id)))),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Add,
                Box::new(HirExpr::Ident(
                    "x".into(),
                    DefId(1),
                    Type::Prim(PrimType::I64),
                    sp
                )),
                Box::new(lit.clone()),
                Type::Prim(PrimType::I64),
            )),
            Some(42)
        );
        let id2 = HirExpr::Ident("x".into(), DefId(1), Type::Prim(PrimType::I64), sp);
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Raw(
                Box::new(id2.clone()),
                Type::Prim(PrimType::I64)
            )),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Tide(
                Box::new(id2.clone()),
                Type::Prim(PrimType::I64)
            )),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::Cascade {
                expr: Box::new(id2.clone()),
                context: None,
                ty: Type::Prim(PrimType::I64)
            }),
            Some(42)
        );
        assert_eq!(
            MirLowerer::expr_span_lo(&HirExpr::While {
                cond: Box::new(id2),
                body: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: sp
                }
            }),
            Some(42)
        );
        assert_eq!(MirLowerer::expr_span_lo(&lit), None);
    }

    #[test]
    fn test_v0610_mir_lower_cast_preserves_target_type() {
        let hir = HirExpr::Cast(
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(42))),
            Type::Prim(PrimType::F64),
        );
        assert_eq!(MirLowerer::expr_span_lo(&hir), None);
        let mut lowerer = MirLowerer::new();
        assert_eq!(lowerer.infer_expr_type(&hir), Type::Prim(PrimType::F64));
        let rv = lowerer.lower_expr(&hir);
        assert!(matches!(rv, Rvalue::Use(Operand::Move(_))));
        assert!(lowerer
            .body
            .locals
            .iter()
            .any(|l| l.ty == Type::Prim(PrimType::F64)));
    }

    #[test]
    fn test_v0840_lower_bytestr_to_constant_bytes() {
        let mut lowerer = MirLowerer::new();
        let hir = HirExpr::Literal(izel_parser::ast::Literal::ByteStr(vec![0x80, 0xff]));
        assert_eq!(lowerer.infer_expr_type(&hir), Type::Prim(PrimType::Str));
        let rv = lowerer.lower_expr(&hir);
        assert!(matches!(
            rv,
            Rvalue::Use(Operand::Constant(Constant::Bytes(ref b))) if b == &[0x80, 0xff]
        ));
        assert_eq!(
            lowerer.operand_type(&Operand::Constant(Constant::Bytes(vec![0xff]))),
            Type::Prim(PrimType::Str)
        );
    }

    #[test]
    fn test_v0870_branch_pattern_matching_guards_and_result_ty() {
        use izel_hir::{HirArm, HirExpr};
        use izel_parser::ast::{Literal, Pattern};

        let mut l = MirLowerer::new();
        let rv = l.lower_expr(&HirExpr::Branch {
            target: Box::new(HirExpr::Literal(Literal::Int(42))),
            arms: vec![
                HirArm {
                    pattern: Pattern::Or(vec![
                        Pattern::Literal(Literal::Int(10)),
                        Pattern::Literal(Literal::Float(1.5)),
                        Pattern::Literal(Literal::Bool(true)),
                        Pattern::Literal(Literal::Str("a".into())),
                        Pattern::Literal(Literal::ByteStr(vec![0x80])),
                        Pattern::Literal(Literal::Nil),
                    ]),
                    bindings: vec![],
                    guard: Some(HirExpr::Literal(Literal::Bool(true))),
                    body: HirExpr::Return(None),
                },
                HirArm {
                    pattern: Pattern::Or(vec![
                        Pattern::Literal(Literal::Int(42)),
                        Pattern::Wildcard,
                    ]),
                    bindings: vec![(
                        "v".into(),
                        izel_resolve::DefId(901),
                        Type::Prim(PrimType::I32),
                    )],
                    guard: Some(HirExpr::Literal(Literal::Bool(false))),
                    body: HirExpr::Literal(Literal::Int(7)),
                },
                HirArm {
                    pattern: Pattern::Literal(Literal::Int(42)),
                    bindings: vec![],
                    guard: None,
                    body: HirExpr::Literal(Literal::Int(99)),
                },
            ],
            ty: Type::Error,
        });
        assert!(matches!(rv, Rvalue::Use(Operand::Copy(_))));

        // Fallback when ty is Error and all arms are Void/Never
        let rv_void = l.lower_expr(&HirExpr::Branch {
            target: Box::new(HirExpr::Literal(Literal::Int(1))),
            arms: vec![HirArm {
                pattern: Pattern::Wildcard,
                bindings: vec![],
                guard: None,
                body: HirExpr::Return(None),
            }],
            ty: Type::Error,
        });
        assert_eq!(rv_void, Rvalue::Use(Operand::Constant(Constant::Int(0))));
    }

    #[test]
    fn test_v0880_unit_branch_pattern_match_never_and_or_variants() {
        use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirParam};
        use izel_parser::ast::{Literal, Pattern};
        use izel_resolve::DefId;
        use izel_span::Span;
        use izel_typeck::type_system::{PrimType, Type};

        let sp = Span::dummy();
        let forge = HirForge {
            def_id: DefId(1),
            name: "pat_never_or_unit".to_string(),
            name_span: sp,
            params: vec![HirParam {
                name: "x".to_string(),
                def_id: DefId(2),
                ty: Type::Prim(PrimType::I32),
                default_value: None,
                is_variadic: false,
                span: sp,
            }],
            ret_type: Type::Prim(PrimType::I32),
            body: Some(HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Branch {
                    target: Box::new(HirExpr::Ident(
                        "x".to_string(),
                        DefId(2),
                        Type::Prim(PrimType::I32),
                        sp,
                    )),
                    arms: vec![
                        HirArm {
                            pattern: Pattern::Tuple(vec![]),
                            bindings: vec![],
                            guard: None,
                            body: HirExpr::Literal(Literal::Int(10)),
                        },
                        HirArm {
                            pattern: Pattern::Or(vec![]),
                            bindings: vec![],
                            guard: None,
                            body: HirExpr::Literal(Literal::Int(15)),
                        },
                        HirArm {
                            pattern: Pattern::Or(vec![
                                Pattern::Literal(Literal::Int(1)),
                                Pattern::Literal(Literal::Int(3)),
                            ]),
                            bindings: vec![],
                            guard: None,
                            body: HirExpr::Literal(Literal::Int(15)),
                        },
                        HirArm {
                            pattern: Pattern::Or(vec![
                                Pattern::Literal(Literal::Int(1)),
                                Pattern::Tuple(vec![]),
                            ]),
                            bindings: vec![],
                            guard: None,
                            body: HirExpr::Literal(Literal::Int(20)),
                        },
                        HirArm {
                            pattern: Pattern::Or(vec![
                                Pattern::Literal(Literal::Int(2)),
                                Pattern::Wildcard,
                            ]),
                            bindings: vec![],
                            guard: None,
                            body: HirExpr::Literal(Literal::Int(30)),
                        },
                    ],
                    ty: Type::Prim(PrimType::I32),
                })),
                span: sp,
            }),
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            span: sp,
        };

        let body = MirLowerer::new().lower_forge(&forge);
        let has_switch = body
            .blocks
            .node_weights()
            .any(|bb| matches!(bb.terminator, Some(Terminator::SwitchInt(_, _, _))));
        let has_goto = body
            .blocks
            .node_weights()
            .any(|bb| matches!(bb.terminator, Some(Terminator::Goto(_))));
        assert!(has_switch);
        assert!(has_goto);
        assert_eq!(
            MirLowerer::new().operand_type(&Operand::Constant(Constant::Nil)),
            Type::Prim(PrimType::Void)
        );
    }

    #[test]
    fn test_v0900_nil_pattern_type_awareness_and_or_truncation() {
        use izel_parser::ast::{Literal, Pattern};
        use izel_typeck::type_system::{PrimType, Type};
        // Void local with Literal::Nil -> Always; I32 local with Literal::Nil -> Never; Optional local -> Cond
        let mut lowerer_void = MirLowerer::new();
        let l_void = lowerer_void.new_local("v".into(), Type::Prim(PrimType::Void));
        assert!(matches!(
            lowerer_void.emit_pattern_match(&Pattern::Literal(Literal::Nil), l_void),
            PatternMatch::Always
        ));
        let l_i32 = lowerer_void.new_local("n".into(), Type::Prim(PrimType::I32));
        assert!(matches!(
            lowerer_void.emit_pattern_match(&Pattern::Literal(Literal::Nil), l_i32),
            PatternMatch::Never
        ));
        let l_opt = lowerer_void.new_local(
            "o".into(),
            Type::Optional(Box::new(Type::Prim(PrimType::I32))),
        );
        assert!(matches!(
            lowerer_void.emit_pattern_match(&Pattern::Literal(Literal::Nil), l_opt),
            PatternMatch::Cond(_)
        ));
        assert!(matches!(
            lowerer_void.emit_pattern_match(&Pattern::Literal(Literal::Nil), Local(999)),
            PatternMatch::Cond(_)
        ));
        // Or(Literal(1), Tuple([])) -> Cond (does not drop supported sibling)
        assert!(matches!(
            lowerer_void.emit_pattern_match(
                &Pattern::Or(vec![
                    Pattern::Literal(Literal::Int(1)),
                    Pattern::Tuple(vec![]),
                ]),
                l_i32
            ),
            PatternMatch::Unsupported
        ));
        assert!(matches!(
            lowerer_void.emit_pattern_match(
                &Pattern::Or(vec![
                    Pattern::Literal(Literal::Int(1)),
                    Pattern::Literal(Literal::Nil),
                ]),
                l_i32
            ),
            PatternMatch::Cond(_)
        ));
        // Or(Literal(1), Wildcard) -> Always and truncates dead pat_eq instruction
        let before = lowerer_void.body.blocks[lowerer_void.current_block]
            .instructions
            .len();
        assert!(matches!(
            lowerer_void.emit_pattern_match(
                &Pattern::Or(vec![Pattern::Literal(Literal::Int(1)), Pattern::Wildcard]),
                l_i32
            ),
            PatternMatch::Always
        ));
        assert_eq!(
            lowerer_void.body.blocks[lowerer_void.current_block]
                .instructions
                .len(),
            before
        );
    }

    #[test]
    fn test_v0910_tco_guards_and_seek_diverging_try() {
        use izel_hir::{HirBlock, HirExpr, HirForge, HirParam, HirStmt};
        use izel_parser::ast::Literal;
        use izel_resolve::DefId;
        use izel_span::Span;
        use izel_typeck::type_system::{PrimType, Type};

        let sp = Span::dummy();
        let make_forge = |has_req: bool, has_ens: bool, body: HirBlock| HirForge {
            name: "f".into(),
            def_id: DefId(10),
            params: vec![HirParam {
                name: "n".into(),
                def_id: DefId(11),
                ty: Type::Prim(PrimType::I32),
                default_value: None,
                is_variadic: false,
                span: sp,
            }],
            ret_type: Type::Prim(PrimType::I32),
            body: Some(body),
            requires: if has_req {
                vec![HirExpr::Literal(Literal::Bool(true))]
            } else {
                vec![]
            },
            ensures: if has_ens {
                vec![HirExpr::Literal(Literal::Bool(true))]
            } else {
                vec![]
            },
            attributes: vec![],
            name_span: sp,
            span: sp,
        };
        let self_call = |args: Vec<HirExpr>| {
            HirExpr::Call(
                Box::new(HirExpr::Ident("f".into(), DefId(10), Type::Error, sp)),
                args,
                vec![],
                Type::Prim(PrimType::I32),
            )
        };

        // (a) wrong arity skips TCO
        let f_arity = make_forge(
            false,
            false,
            HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Return(Some(Box::new(self_call(vec![])))))),
                span: sp,
            },
        );
        let mut l1 = MirLowerer::new();
        let m1 = l1.lower_forge(&f_arity);
        assert!(m1.blocks.node_weights().any(|b| b
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::Call { .. }))));

        // (b) active zone skips TCO
        let f_zone = make_forge(
            false,
            false,
            HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Zone {
                    name: "z".into(),
                    body: HirBlock {
                        stmts: vec![],
                        expr: Some(Box::new(HirExpr::Return(Some(Box::new(self_call(vec![
                            HirExpr::Literal(Literal::Int(1)),
                        ])))))),
                        span: sp,
                    },
                    ty: Type::Prim(PrimType::I32),
                })),
                span: sp,
            },
        );
        let mut l2 = MirLowerer::new();
        let m2 = l2.lower_forge(&f_zone);
        assert!(m2.blocks.node_weights().any(|b| b
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::Call { .. }))));

        // (c) check_contracts with requires only, ensures only, and neither
        let ret_self = HirBlock {
            stmts: vec![],
            expr: Some(Box::new(HirExpr::Return(Some(Box::new(self_call(vec![
                HirExpr::Literal(Literal::Int(1)),
            ])))))),
            span: sp,
        };
        for (req, ens, expect_call) in [
            (true, false, true),
            (false, true, true),
            (false, false, false),
        ] {
            let mut l = MirLowerer::new();
            l.check_contracts = true;
            let m = l.lower_forge(&make_forge(req, ens, ret_self.clone()));
            let has_call = m.blocks.node_weights().any(|b| {
                b.instructions
                    .iter()
                    .any(|i| matches!(i, Instruction::Call { .. }))
            });
            assert_eq!(has_call, expect_call, "req={req} ens={ens}");
        }

        // (d) diverging argument inside TCO call (terminator already set before Goto)
        let f_div = make_forge(
            false,
            false,
            HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Return(Some(Box::new(self_call(vec![
                    HirExpr::Return(Some(Box::new(HirExpr::Literal(Literal::Int(7))))),
                ])))))),
                span: sp,
            },
        );
        let mut l_div = MirLowerer::new();
        let m_div = l_div.lower_forge(&f_div);
        assert!(m_div
            .blocks
            .node_weights()
            .any(|b| matches!(b.terminator, Some(Terminator::Return(_)))));

        // (e) Seek with diverging try block (try_end terminator already Some)
        let f_seek = make_forge(
            false,
            false,
            HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Seek {
                    body: HirBlock {
                        stmts: vec![],
                        expr: Some(Box::new(HirExpr::Return(Some(Box::new(HirExpr::Literal(
                            Literal::Int(9),
                        )))))),
                        span: sp,
                    },
                    catch_var: None,
                    catch_body: Some(HirBlock {
                        stmts: vec![],
                        expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                        span: sp,
                    }),
                    ty: Type::Prim(PrimType::I32),
                })],
                expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                span: sp,
            },
        );
        let mut l_seek = MirLowerer::new();
        let m_seek = l_seek.lower_forge(&f_seek);
        assert!(m_seek.blocks.node_count() >= 3);
    }

    #[test]
    fn test_v0950_mir_lower_array_expr() {
        let mut lowerer = MirLowerer::new();
        let arr_ty = Type::Slice(Box::new(Type::Prim(PrimType::I32)));
        let non_empty = HirExpr::Array(
            vec![
                HirExpr::Literal(izel_parser::ast::Literal::Int(1)),
                HirExpr::Literal(izel_parser::ast::Literal::Int(2)),
            ],
            arr_ty.clone(),
        );
        assert_eq!(lowerer.infer_expr_type(&non_empty), arr_ty);
        let _ = lowerer.lower_expr(&non_empty);
        let empty = HirExpr::Array(vec![], arr_ty);
        let _ = lowerer.lower_expr(&empty);
    }

    #[test]
    fn test_v0990_mir_lower_array_repeat_const_expr_and_tail_span() {
        let count_expr = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Add,
            Box::new(HirExpr::Binary(
                izel_parser::ast::BinaryOp::Mul,
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(3))),
                Type::Prim(PrimType::I64),
            )),
            Box::new(HirExpr::Binary(
                izel_parser::ast::BinaryOp::Sub,
                Box::new(HirExpr::Binary(
                    izel_parser::ast::BinaryOp::Div,
                    Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(6))),
                    Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
                    Type::Prim(PrimType::I64),
                )),
                Box::new(HirExpr::Binary(
                    izel_parser::ast::BinaryOp::Rem,
                    Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(5))),
                    Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(3))),
                    Type::Prim(PrimType::I64),
                )),
                Type::Prim(PrimType::I64),
            )),
            Type::Prim(PrimType::I64),
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&count_expr), Some(7));
        let neg_expr = HirExpr::Unary(
            izel_parser::ast::UnaryOp::Neg,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            Type::Prim(PrimType::I64),
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&neg_expr), Some(-1));
        let unsupported_bin = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Eq,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
            Type::Prim(PrimType::I64),
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&unsupported_bin), None);
        let non_const = HirExpr::Literal(izel_parser::ast::Literal::Bool(true));
        let neg_non_const = HirExpr::Unary(
            izel_parser::ast::UnaryOp::Neg,
            Box::new(non_const.clone()),
            Type::Prim(PrimType::I64),
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&neg_non_const), None);
        let bin_l_none = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Add,
            Box::new(non_const.clone()),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            Type::Prim(PrimType::I64),
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&bin_l_none), None);
        let bin_r_none = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Add,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            Box::new(non_const),
            Type::Prim(PrimType::I64),
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&bin_r_none), None);

        let mut lowerer = MirLowerer::new();
        let ar_expr = HirExpr::ArrayRepeat(
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(1))),
            Box::new(HirExpr::Binary(
                izel_parser::ast::BinaryOp::Add,
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
                Type::Prim(PrimType::I64),
            )),
            Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        );
        let rv = lowerer.lower_expr(&ar_expr);
        assert!(matches!(&rv, Rvalue::Array(ops) if ops.len() == 4));
        assert!(
            !lowerer.body.blocks[lowerer.body.entry]
                .instructions
                .iter()
                .any(|i| matches!(i, Instruction::Assert(_, _))),
            "const-expr ArrayRepeat must not emit invalid count trap"
        );

        // Verify tail expression populates instr_spans (including multi-block Given tail)
        let mut l2 = MirLowerer::new();
        let tail_sp = izel_span::Span::new(
            izel_span::BytePos(10),
            izel_span::BytePos(11),
            izel_span::SourceId(0),
        );
        let blk = HirBlock {
            stmts: vec![],
            expr: Some(Box::new(HirExpr::Given {
                cond: Box::new(HirExpr::Ident(
                    "c".into(),
                    izel_resolve::DefId(2),
                    Type::Prim(PrimType::Bool),
                    tail_sp,
                )),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                        1,
                    )))),
                    span: tail_sp,
                },
                else_expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    2,
                )))),
                ty: Type::Prim(PrimType::I64),
            })),
            span: tail_sp,
        };
        let _ = l2.lower_block(&blk);
        assert!(
            l2.body.instr_spans.values().any(|&lo| lo == 10),
            "expected tail expression span 10 in instr_spans: {:?}",
            l2.body.instr_spans
        );
    }

    #[test]
    fn test_v0960_mir_lower_each_move_array_repeat_and_cast_rvalue_type() {
        let mut lowerer = MirLowerer::new();
        let slice_ty = Type::Slice(Box::new(Type::Prim(PrimType::I32)));
        let small = HirExpr::ArrayRepeat(
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(5))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(3))),
            slice_ty.clone(),
        );
        let rv_small = lowerer.lower_expr(&small);
        assert!(matches!(&rv_small, Rvalue::Array(ops) if ops.len() == 3));
        assert_eq!(
            lowerer.infer_rvalue_type(&rv_small),
            Type::Slice(Box::new(Type::Prim(PrimType::I32)))
        );

        let large = HirExpr::ArrayRepeat(
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(5))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(300))),
            slice_ty.clone(),
        );
        let rv_large = lowerer.lower_expr(&large);
        assert!(matches!(&rv_large, Rvalue::Array(ops) if ops.is_empty()));
        assert!(lowerer.body.blocks[lowerer.current_block]
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::Assert(_, msg) if msg.contains("array repeat"))));

        let rv_empty = Rvalue::Array(vec![]);
        assert_eq!(
            lowerer.infer_rvalue_type(&rv_empty),
            Type::Slice(Box::new(Type::Prim(PrimType::I64)))
        );

        let rv_cast = Rvalue::Cast(
            Operand::Constant(Constant::Int(1)),
            Type::Prim(PrimType::U64),
        );
        assert_eq!(
            lowerer.infer_rvalue_type(&rv_cast),
            Type::Prim(PrimType::U64)
        );

        // Each over a non-Copy (Slice) local -> Move -> Rvalue::Ref borrow
        let l_slice = lowerer.new_local("items".to_string(), slice_ty.clone());
        lowerer.vars.insert(izel_resolve::DefId(9001), l_slice);
        let each_expr = HirExpr::Each {
            var: "it".to_string(),
            iter: Box::new(HirExpr::Ident(
                "items".to_string(),
                izel_resolve::DefId(9001),
                slice_ty,
                Span::dummy(),
            )),
            body: HirBlock {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            },
        };
        let _ = lowerer.lower_expr(&each_expr);

        // Multi-block statement inside lower_block with a valid Span so instr_spans
        // propagates to newly created basic blocks.
        let mut span_lowerer = MirLowerer::new();
        let sp = izel_span::Span::new(
            izel_span::BytePos(10),
            izel_span::BytePos(20),
            izel_span::SourceId(0),
        );
        let l_items = span_lowerer.new_local(
            "items".to_string(),
            Type::Slice(Box::new(Type::Prim(PrimType::I32))),
        );
        span_lowerer.vars.insert(izel_resolve::DefId(9003), l_items);
        let multi_init = HirExpr::Each {
            var: "it".to_string(),
            iter: Box::new(HirExpr::Ident(
                "items".to_string(),
                izel_resolve::DefId(9003),
                Type::Slice(Box::new(Type::Prim(PrimType::I32))),
                sp,
            )),
            body: HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(
                    1,
                )))),
                span: sp,
            },
        };
        let multi_blk = HirBlock {
            stmts: vec![HirStmt::Let {
                name: "x".to_string(),
                def_id: izel_resolve::DefId(9002),
                ty: Type::Prim(PrimType::I32),
                init: Some(multi_init),
                span: sp,
            }],
            expr: None,
            span: sp,
        };
        let _ = span_lowerer.lower_block(&multi_blk);
        assert!(span_lowerer.body.instr_spans.values().any(|&lo| lo == 10));
    }

    #[test]
    fn test_v01000_eval_hir_const_int_bitwise_and_shift_parity() {
        let ty = Type::Prim(PrimType::I64);
        let int_lit = |n: i128| Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(n)));
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Unary(
                izel_parser::ast::UnaryOp::BitNot,
                int_lit(-5),
                ty.clone()
            )),
            Some(4)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Unary(
                izel_parser::ast::UnaryOp::BitNot,
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
                ty.clone()
            )),
            None
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::BitAnd,
                int_lit(7),
                int_lit(3),
                ty.clone()
            )),
            Some(3)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::BitOr,
                int_lit(4),
                int_lit(2),
                ty.clone()
            )),
            Some(6)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::BitXor,
                int_lit(5),
                int_lit(1),
                ty.clone()
            )),
            Some(4)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shl,
                int_lit(1),
                int_lit(3),
                ty.clone()
            )),
            Some(8)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shl,
                int_lit(1),
                int_lit(128),
                ty.clone()
            )),
            None
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shr,
                int_lit(16),
                int_lit(2),
                ty.clone()
            )),
            Some(4)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shr,
                int_lit(16),
                int_lit(-1),
                ty.clone()
            )),
            None
        );
    }

    #[test]
    fn test_v01010_eval_hir_const_int_width_and_unsigned_shifts() {
        let int_lit = |n: i128| Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(n)));
        let widths = [
            (Type::Prim(PrimType::I8), 8),
            (Type::Prim(PrimType::U8), 8),
            (Type::Prim(PrimType::I16), 16),
            (Type::Prim(PrimType::U16), 16),
            (Type::Prim(PrimType::I32), 32),
            (Type::Prim(PrimType::U32), 32),
            (Type::Prim(PrimType::I64), 64),
            (Type::Prim(PrimType::U64), 64),
            (Type::Prim(PrimType::I128), 128),
            (Type::Prim(PrimType::U128), 128),
        ];
        for (ty, bits) in widths {
            assert!(MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shl,
                int_lit(1),
                int_lit(bits),
                ty.clone()
            ))
            .is_none());
            assert!(MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shr,
                int_lit(1),
                int_lit(bits),
                ty.clone()
            ))
            .is_none());
        }
        // Unsigned logical right shift of -1 as u8 >> 1 == 127, and u128 >> 127 == 1
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shr,
                int_lit(-1),
                int_lit(1),
                Type::Prim(PrimType::U8),
            )),
            Some(127)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Shr,
                int_lit(-1),
                int_lit(127),
                Type::Prim(PrimType::U128),
            )),
            Some(1)
        );
        assert!(MirLowerer::eval_hir_const_int(&HirExpr::Binary(
            izel_parser::ast::BinaryOp::Div,
            int_lit(10),
            int_lit(0),
            Type::Prim(PrimType::I64),
        ))
        .is_none());
        assert!(MirLowerer::eval_hir_const_int(&HirExpr::Binary(
            izel_parser::ast::BinaryOp::Rem,
            int_lit(10),
            int_lit(0),
            Type::Prim(PrimType::I64),
        ))
        .is_none());
        // Narrow signed MIN / -1 and MIN % -1 must match i128 checked_div/rem (return None).
        assert!(MirLowerer::eval_hir_const_int(&HirExpr::Binary(
            izel_parser::ast::BinaryOp::Div,
            int_lit(-128),
            int_lit(-1),
            Type::Prim(PrimType::I8),
        ))
        .is_none());
        assert!(MirLowerer::eval_hir_const_int(&HirExpr::Binary(
            izel_parser::ast::BinaryOp::Rem,
            int_lit(-128),
            int_lit(-1),
            Type::Prim(PrimType::I8),
        ))
        .is_none());
        // Unnormalized rhs on narrow unsigned type masks cleanly before arithmetic.
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Binary(
                izel_parser::ast::BinaryOp::Div,
                int_lit(20),
                int_lit(258),
                Type::Prim(PrimType::U8),
            )),
            Some(10)
        );
    }

    #[test]
    fn test_v01060_eval_hir_const_int_cast() {
        let int_lit = |n: i128| Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(n)));
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(int_lit(259), Type::Prim(PrimType::U8))),
            Some(3)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(int_lit(200), Type::Prim(PrimType::I8))),
            Some(-56)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(int_lit(4), Type::Prim(PrimType::I32))),
            Some(4)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(int_lit(4), Type::Prim(PrimType::F64))),
            None
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(true))),
                Type::Prim(PrimType::I32),
            )),
            Some(1)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Bool(false))),
                Type::Prim(PrimType::I32),
            )),
            Some(0)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Float(3.9))),
                Type::Prim(PrimType::I32),
            )),
            Some(3)
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Float(f64::NAN))),
                Type::Prim(PrimType::I32),
            )),
            None
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&HirExpr::Cast(
                Box::new(HirExpr::Literal(izel_parser::ast::Literal::Str("x".into()))),
                Type::Prim(PrimType::I32),
            )),
            None
        );
    }

    #[test]
    fn test_v01090_eval_hir_const_int_unsigned_div_rem_u128_and_u8() {
        let u128_ty = Type::Prim(PrimType::U128);
        let u8_ty = Type::Prim(PrimType::U8);
        let div_u128 = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Div,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(-1))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
            u128_ty.clone(),
        );
        let rem_u128 = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Rem,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(-1))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
            u128_ty,
        );
        assert_eq!(
            MirLowerer::eval_hir_const_int(&div_u128),
            Some((u128::MAX / 2) as i128)
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&rem_u128), Some(1));

        let div_u8 = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Div,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(255))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
            u8_ty.clone(),
        );
        let rem_u8 = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Rem,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(255))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(2))),
            u8_ty,
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&div_u8), Some(127));
        assert_eq!(MirLowerer::eval_hir_const_int(&rem_u8), Some(1));
        let div_u8_zero = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Div,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(10))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(0))),
            Type::Prim(PrimType::U8),
        );
        let rem_u8_zero = HirExpr::Binary(
            izel_parser::ast::BinaryOp::Rem,
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(10))),
            Box::new(HirExpr::Literal(izel_parser::ast::Literal::Int(0))),
            Type::Prim(PrimType::U8),
        );
        assert_eq!(MirLowerer::eval_hir_const_int(&div_u8_zero), None);
        assert_eq!(MirLowerer::eval_hir_const_int(&rem_u8_zero), None);
    }

    #[test]
    fn test_v100_raii_drop_hooks_and_expr_type_inference() {
        use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirParam, HirStmt};
        use izel_parser::ast::{Literal, Pattern};
        use izel_resolve::DefId;
        use izel_span::Span;
        use izel_typeck::type_system::{Lifetime, PrimType, Type};

        let sp = Span::dummy();
        let mut lowerer = MirLowerer::new();
        let shape_def = DefId(99001);
        lowerer.register_drop_hook(shape_def, "Res_drop".to_string());

        // Exercise track_drop when drop_scopes is empty
        lowerer.track_drop(Local(0), "__izel_auto_free".to_string());

        // Exercise infer_expr_type for Block, Given, Branch, Zone, Call
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Block {
                block: HirBlock {
                    stmts: vec![],
                    expr: Some(Box::new(HirExpr::Literal(Literal::Float(2.5)))),
                    span: sp,
                },
                ty: Type::Error,
            }),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Block {
                block: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: sp,
                },
                ty: Type::Error,
            }),
            Type::Prim(PrimType::Void)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Given {
                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: Some(Box::new(HirExpr::Literal(Literal::Float(1.0)))),
                    span: sp,
                },
                else_expr: Some(Box::new(HirExpr::Literal(Literal::Float(2.0)))),
                ty: Type::Error,
            }),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Given {
                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: sp,
                },
                else_expr: Some(Box::new(HirExpr::Literal(Literal::Float(3.0)))),
                ty: Type::Error,
            }),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Given {
                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: None,
                    span: sp,
                },
                else_expr: None,
                ty: Type::Error,
            }),
            Type::Prim(PrimType::Void)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Branch {
                target: Box::new(HirExpr::Literal(Literal::Int(1))),
                arms: vec![HirArm {
                    pattern: Pattern::Wildcard,
                    bindings: vec![],
                    guard: None,
                    body: HirExpr::Literal(Literal::Float(4.0)),
                }],
                ty: Type::Error,
            }),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Branch {
                target: Box::new(HirExpr::Literal(Literal::Int(1))),
                arms: vec![],
                ty: Type::Error,
            }),
            Type::Prim(PrimType::Void)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Zone {
                name: "z".to_string(),
                body: HirBlock {
                    stmts: vec![],
                    expr: Some(Box::new(HirExpr::Literal(Literal::Float(5.0)))),
                    span: sp,
                },
                ty: Type::Error,
            }),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "concat".to_string(),
                    DefId(1),
                    Type::Error,
                    sp
                )),
                vec![],
                vec![],
                Type::Error,
            )),
            Type::Prim(PrimType::Str)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "vec_new".to_string(),
                    DefId(2),
                    Type::Error,
                    sp
                )),
                vec![],
                vec![],
                Type::Error,
            )),
            Type::Pointer(Box::new(Type::Prim(PrimType::U8)), false, Lifetime::Static)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "unknown_fn".to_string(),
                    DefId(3),
                    Type::Error,
                    sp
                )),
                vec![],
                vec![],
                Type::Error,
            )),
            Type::Error
        );

        let s_def = DefId(99010);
        let r_def = DefId(99011);
        let forge = HirForge {
            name: "raii_full".to_string(),
            def_id: DefId(99020),
            params: vec![HirParam {
                name: "flag".to_string(),
                def_id: DefId(99009),
                ty: Type::Prim(PrimType::Bool),
                default_value: None,
                is_variadic: false,
                span: sp,
            }],
            ret_type: Type::Prim(PrimType::Str),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "s".to_string(),
                        def_id: s_def,
                        ty: Type::Var(1),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "concat".to_string(),
                                DefId(1),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Literal(Literal::Str("a".to_string())),
                                HirExpr::Literal(Literal::Str("b".to_string())),
                            ],
                            vec![],
                            Type::Prim(PrimType::Str),
                        )),
                        span: sp,
                    },
                    HirStmt::Assign {
                        def_id: s_def,
                        expr: HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "to_upper".to_string(),
                                DefId(4),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Ident(
                                "s".to_string(),
                                s_def,
                                Type::Prim(PrimType::Str),
                                sp,
                            )],
                            vec![],
                            Type::Prim(PrimType::Str),
                        ),
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "r".to_string(),
                        def_id: r_def,
                        ty: Type::Adt(shape_def),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "Res".to_string(),
                                shape_def,
                                Type::Adt(shape_def),
                                sp,
                            )),
                            vec![HirExpr::Literal(Literal::Int(1))],
                            vec![],
                            Type::Adt(shape_def),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Return(Some(Box::new(HirExpr::Ident(
                        "s".to_string(),
                        s_def,
                        Type::Prim(PrimType::Str),
                        sp,
                    ))))),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };
        let body = lowerer.lower_forge(&forge);
        let all_calls: Vec<String> = body
            .blocks
            .node_weights()
            .flat_map(|bb| bb.instructions.iter())
            .filter_map(|i| match i {
                Instruction::Call(_, name, _) => Some(name.clone()),
                _ => None,
            })
            .collect();
        assert!(all_calls.contains(&"__izel_auto_free".to_string()));
        assert!(all_calls.contains(&"Res_drop".to_string()));

        // Additional Pillar 1+2 branch coverage: zone_new/strmap_new, move-on-let, init:None, consuming call, fn_ty Call
        assert_eq!(
            MirLowerer::auto_drop_fn_for_call("zone_new"),
            Some("zone_free")
        );
        assert_eq!(
            MirLowerer::auto_drop_fn_for_call("strmap_new"),
            Some("strmap_free")
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "fn_val".to_string(),
                    DefId(5),
                    Type::Function {
                        params: vec![],
                        ret: Box::new(Type::Prim(PrimType::F64)),
                        effects: izel_typeck::type_system::EffectSet::Concrete(vec![]),
                    },
                    sp,
                )),
                vec![],
                vec![],
                Type::Error,
            )),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            lowerer.infer_expr_type(&HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "typed_fn".to_string(),
                    DefId(6),
                    Type::Error,
                    sp
                )),
                vec![],
                vec![],
                Type::Prim(PrimType::Bool),
            )),
            Type::Prim(PrimType::Bool)
        );

        let a_def = DefId(99030);
        let b_def = DefId(99031);
        let c_def = DefId(99032);
        let u_def = DefId(99033);
        let r2_def = DefId(99034);
        let forge2 = HirForge {
            name: "raii_scope_and_moves".to_string(),
            def_id: DefId(99040),
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "u".to_string(),
                        def_id: u_def,
                        ty: Type::Prim(PrimType::I32),
                        init: None,
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "a".to_string(),
                        def_id: a_def,
                        ty: Type::Prim(PrimType::Str),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "concat".to_string(),
                                DefId(1),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Literal(Literal::Str("x".to_string())),
                                HirExpr::Literal(Literal::Str("y".to_string())),
                            ],
                            vec![],
                            Type::Prim(PrimType::Str),
                        )),
                        span: sp,
                    },
                    // Move owned local a -> b
                    HirStmt::Let {
                        name: "b".to_string(),
                        def_id: b_def,
                        ty: Type::Prim(PrimType::Str),
                        init: Some(HirExpr::Ident(
                            "a".to_string(),
                            a_def,
                            Type::Prim(PrimType::Str),
                            sp,
                        )),
                        span: sp,
                    },
                    // Let with Type::Var and unknown call (exercises infer_rvalue_type fallback)
                    HirStmt::Let {
                        name: "c".to_string(),
                        def_id: c_def,
                        ty: Type::Var(2),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "unknown_fn".to_string(),
                                DefId(3),
                                Type::Error,
                                sp,
                            )),
                            vec![],
                            vec![],
                            Type::Error,
                        )),
                        span: sp,
                    },
                    // Shape with drop hook passed to another function (moves/untracks)
                    HirStmt::Let {
                        name: "r2".to_string(),
                        def_id: r2_def,
                        ty: Type::Adt(shape_def),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "Res".to_string(),
                                shape_def,
                                Type::Adt(shape_def),
                                sp,
                            )),
                            vec![HirExpr::Literal(Literal::Int(2))],
                            vec![],
                            Type::Adt(shape_def),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "consume_res".to_string(),
                            DefId(99050),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "r2".to_string(),
                            r2_def,
                            Type::Adt(shape_def),
                            sp,
                        )],
                        vec![],
                        Type::Prim(PrimType::Void),
                    )),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };
        let body2 = lowerer.lower_forge(&forge2);
        let calls2: Vec<String> = body2
            .blocks
            .node_weights()
            .flat_map(|bb| bb.instructions.iter())
            .filter_map(|i| match i {
                Instruction::Call(_, name, _) => Some(name.clone()),
                _ => None,
            })
            .collect();
        assert!(calls2.contains(&"__izel_auto_free".to_string()));
        // Passing `r2` to a non-drop observer must NOT suppress its scope-exit Res_drop.
        assert!(calls2.contains(&"Res_drop".to_string()));

        // Cover remaining v1.0.0 MIR lowerer branches:
        let mut l3 = MirLowerer::new();
        assert_eq!(
            l3.resolve_drop_fn_for_binding(
                &HirExpr::Ident(
                    "unbound".to_string(),
                    DefId(88001),
                    Type::Prim(PrimType::I32),
                    sp
                ),
                &Type::Prim(PrimType::I32),
            ),
            None
        );
        let non_ident_call = HirExpr::Call(
            Box::new(HirExpr::Literal(Literal::Int(0))),
            vec![],
            vec![],
            Type::Error,
        );
        assert_eq!(
            l3.resolve_drop_fn_for_binding(&non_ident_call, &Type::Error),
            None
        );
        assert_eq!(l3.infer_expr_type(&non_ident_call), Type::Error);
        // Untracked ident in self.vars (untrack_drop -> None) & ADT without drop hook
        let untracked_def = DefId(88099);
        l3.vars.insert(untracked_def, Local(0));
        assert_eq!(
            l3.resolve_drop_fn_for_binding(
                &HirExpr::Ident(
                    "untracked".to_string(),
                    untracked_def,
                    Type::Prim(PrimType::I32),
                    sp
                ),
                &Type::Adt(DefId(88098)),
            ),
            None
        );

        // lower_stmt with empty drop_scopes and Type::Var refined via infer_rvalue_type (Bool)
        l3.drop_scopes.clear();
        l3.lower_stmt(&HirStmt::Let {
            name: "no_scope_var".to_string(),
            def_id: DefId(88002),
            ty: Type::Var(0),
            init: Some(HirExpr::Loop {
                body: HirBlock {
                    stmts: vec![HirStmt::Expr(HirExpr::Break)],
                    expr: None,
                    span: sp,
                },
            }),
            span: sp,
        });

        // Forge exercising: yielded tracked local in inner block + diverging assign + self-rec TCO skipped due to pending drop
        let rec_def = DefId(88010);
        let n_def = DefId(88011);
        let blk_s_def = DefId(88012);
        let mut_s_def = DefId(88013);
        let forge3 = HirForge {
            name: "rec_with_drops".to_string(),
            def_id: rec_def,
            params: vec![HirParam {
                name: "n".to_string(),
                def_id: n_def,
                ty: Type::Prim(PrimType::I32),
                default_value: None,
                is_variadic: false,
                span: sp,
            }],
            ret_type: Type::Prim(PrimType::I32),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Expr(HirExpr::Block {
                        block: HirBlock {
                            stmts: vec![HirStmt::Let {
                                name: "blk_s".to_string(),
                                def_id: blk_s_def,
                                ty: Type::Prim(PrimType::Str),
                                init: Some(HirExpr::Call(
                                    Box::new(HirExpr::Ident(
                                        "concat".to_string(),
                                        DefId(1),
                                        Type::Error,
                                        sp,
                                    )),
                                    vec![],
                                    vec![],
                                    Type::Prim(PrimType::Str),
                                )),
                                span: sp,
                            }],
                            expr: Some(Box::new(HirExpr::Ident(
                                "blk_s".to_string(),
                                blk_s_def,
                                Type::Prim(PrimType::Str),
                                sp,
                            ))),
                            span: sp,
                        },
                        ty: Type::Prim(PrimType::Str),
                    }),
                    HirStmt::Let {
                        name: "mut_s".to_string(),
                        def_id: mut_s_def,
                        ty: Type::Prim(PrimType::Str),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "concat".to_string(),
                                DefId(1),
                                Type::Error,
                                sp,
                            )),
                            vec![],
                            vec![],
                            Type::Prim(PrimType::Str),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Given {
                        cond: Box::new(HirExpr::Literal(Literal::Bool(false))),
                        then_block: HirBlock {
                            stmts: vec![HirStmt::Assign {
                                def_id: mut_s_def,
                                expr: HirExpr::Block {
                                    block: HirBlock {
                                        stmts: vec![HirStmt::Expr(HirExpr::Return(Some(
                                            Box::new(HirExpr::Literal(Literal::Int(0))),
                                        )))],
                                        expr: None,
                                        span: sp,
                                    },
                                    ty: Type::Prim(PrimType::Str),
                                },
                                span: sp,
                            }],
                            expr: None,
                            span: sp,
                        },
                        else_expr: None,
                        ty: Type::Prim(PrimType::Void),
                    }),
                    HirStmt::Expr(HirExpr::Return(Some(Box::new(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "rec_with_drops".to_string(),
                            rec_def,
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "n".to_string(),
                            n_def,
                            Type::Prim(PrimType::I32),
                            sp,
                        )],
                        vec![],
                        Type::Prim(PrimType::I32),
                    ))))),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };
        let body3 = l3.lower_forge(&forge3);
        assert!(body3.blocks.node_count() > 0);
    }
    #[test]
    fn test_v100_unit_raii_final_four_branches() {
        use izel_hir::{HirBlock, HirExpr, HirForge, HirParam, HirStmt};
        use izel_parser::ast::Literal;
        use izel_resolve::DefId;
        use izel_span::{BytePos, SourceId, Span};
        use izel_typeck::type_system::{PrimType, Type};

        let sp = Span::new(BytePos(0), BytePos(0), SourceId(0));
        let mut lowerer = MirLowerer::new();
        let plain_adt = DefId(89102);
        let h_def = DefId(89110);
        let s_def = DefId(89111);

        let void_with_tail = HirForge {
            name: "unit_void_tail_and_calls".to_string(),
            name_span: sp,
            def_id: DefId(89120),
            attributes: vec![],
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "h".to_string(),
                        def_id: h_def,
                        ty: Type::Adt(plain_adt),
                        init: Some(HirExpr::Literal(Literal::Int(1))),
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "s".to_string(),
                        def_id: s_def,
                        ty: Type::Prim(PrimType::Str),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "concat".to_string(),
                                DefId(1),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Literal(Literal::Str("a".to_string())),
                                HirExpr::Literal(Literal::Str("b".to_string())),
                            ],
                            vec![],
                            Type::Prim(PrimType::Str),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "use_adt".to_string(),
                            DefId(89190),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "h".to_string(),
                            h_def,
                            Type::Adt(plain_adt),
                            sp,
                        )],
                        vec![],
                        Type::Prim(PrimType::Void),
                    )),
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "str_free".to_string(),
                            DefId(89191),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "s".to_string(),
                            s_def,
                            Type::Prim(PrimType::Str),
                            sp,
                        )],
                        vec![],
                        Type::Prim(PrimType::Void),
                    )),
                ],
                expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            span: sp,
        };
        let _ = lowerer.lower_forge(&void_with_tail);

        let rec_def = DefId(89130);
        let p_def = DefId(89131);
        let tmp_def = DefId(89132);
        let rec_with_drop = HirForge {
            name: "unit_rec_with_drop".to_string(),
            name_span: sp,
            def_id: rec_def,
            attributes: vec![],
            params: vec![HirParam {
                name: "n".to_string(),
                def_id: p_def,
                ty: Type::Prim(PrimType::I32),
                default_value: None,
                is_variadic: false,
                span: sp,
            }],
            ret_type: Type::Prim(PrimType::I32),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "tmp".to_string(),
                        def_id: tmp_def,
                        ty: Type::Prim(PrimType::Str),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "concat".to_string(),
                                DefId(1),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Literal(Literal::Str("x".to_string())),
                                HirExpr::Literal(Literal::Str("y".to_string())),
                            ],
                            vec![],
                            Type::Prim(PrimType::Str),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Return(Some(Box::new(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "unit_rec_with_drop".to_string(),
                            rec_def,
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "n".to_string(),
                            p_def,
                            Type::Prim(PrimType::I32),
                            sp,
                        )],
                        vec![],
                        Type::Prim(PrimType::I32),
                    ))))),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            span: sp,
        };
        let _ = lowerer.lower_forge(&rec_with_drop);
    }

    #[test]
    fn test_v100_unit_track_a_raii_soundness_and_coverage() {
        use super::MirLowerer;
        use crate::Instruction;
        use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirStmt};
        use izel_parser::ast::{Literal, Pattern};
        use izel_resolve::DefId;
        use izel_span::{BytePos, SourceId, Span};
        use izel_typeck::type_system::{PrimType, Type};

        let sp = Span::new(BytePos(0), BytePos(0), SourceId(0));
        let str_ty = Type::Prim(PrimType::Str);
        let i32_ty = Type::Prim(PrimType::I32);
        let void_ty = Type::Prim(PrimType::Void);
        let ptr_ty = Type::Pointer(
            Box::new(Type::Prim(PrimType::U8)),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );

        let count_calls = |body: &crate::MirBody, name: &str| -> usize {
            body.blocks
                .node_weights()
                .flat_map(|bb| bb.instructions.iter())
                .filter(|i| matches!(i, Instruction::Call(_, n, _) if n == name))
                .count()
        };

        // 1. Self-assignment (s = s) must not emit old_df(s), and s is still dropped once at scope exit.
        {
            let mut lowerer = MirLowerer::new();
            let s_def = DefId(91001);
            let forge = HirForge {
                name: "self_assign".to_string(),
                name_span: sp,
                def_id: DefId(91010),
                attributes: vec![],
                params: vec![],
                ret_type: void_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        HirStmt::Let {
                            name: "s".to_string(),
                            def_id: s_def,
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "concat".to_string(),
                                    DefId(1),
                                    Type::Error,
                                    sp,
                                )),
                                vec![
                                    HirExpr::Literal(Literal::Str("a".to_string())),
                                    HirExpr::Literal(Literal::Str("b".to_string())),
                                ],
                                vec![],
                                str_ty.clone(),
                            )),
                            span: sp,
                        },
                        HirStmt::Assign {
                            def_id: s_def,
                            expr: HirExpr::Ident("s".to_string(), s_def, str_ty.clone(), sp),
                            span: sp,
                        },
                    ],
                    expr: None,
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                span: sp,
            };
            let body = lowerer.lower_forge(&forge);
            assert_eq!(count_calls(&body, "__izel_auto_free"), 1);
        }

        // 2. Per-parameter consuming calls: strmap_set / write_ptr do NOT untrack arg 0;
        //    json_free_str DOES untrack arg 0; vec_push_grow(v, 10) avoids old_df(v).
        {
            let mut lowerer = MirLowerer::new();
            let m_def = DefId(91101);
            let p_def = DefId(91102);
            let j_def = DefId(91103);
            let v_def = DefId(91104);
            let forge = HirForge {
                name: "per_param_consume".to_string(),
                name_span: sp,
                def_id: DefId(91110),
                attributes: vec![],
                params: vec![],
                ret_type: void_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        HirStmt::Let {
                            name: "m".to_string(),
                            def_id: m_def,
                            ty: ptr_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "strmap_new".to_string(),
                                    DefId(2),
                                    Type::Error,
                                    sp,
                                )),
                                vec![HirExpr::Literal(Literal::Int(4))],
                                vec![],
                                ptr_ty.clone(),
                            )),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "strmap_set".to_string(),
                                DefId(3),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Ident("m".to_string(), m_def, ptr_ty.clone(), sp),
                                HirExpr::Literal(Literal::Str("k".to_string())),
                                HirExpr::Literal(Literal::Int(1)),
                            ],
                            vec![],
                            void_ty.clone(),
                        )),
                        HirStmt::Let {
                            name: "p".to_string(),
                            def_id: p_def,
                            ty: ptr_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "map_new".to_string(),
                                    DefId(4),
                                    Type::Error,
                                    sp,
                                )),
                                vec![HirExpr::Literal(Literal::Int(4))],
                                vec![],
                                ptr_ty.clone(),
                            )),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "write_ptr".to_string(),
                                DefId(5),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Ident("p".to_string(), p_def, ptr_ty.clone(), sp),
                                HirExpr::Literal(Literal::Int(0)),
                                HirExpr::Literal(Literal::Int(0)),
                            ],
                            vec![],
                            void_ty.clone(),
                        )),
                        HirStmt::Let {
                            name: "j".to_string(),
                            def_id: j_def,
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "env_get_or".to_string(),
                                    DefId(6),
                                    Type::Error,
                                    sp,
                                )),
                                vec![
                                    HirExpr::Literal(Literal::Str("FOO".to_string())),
                                    HirExpr::Literal(Literal::Str("bar".to_string())),
                                ],
                                vec![],
                                str_ty.clone(),
                            )),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "json_free_str".to_string(),
                                DefId(7),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Ident("j".to_string(), j_def, str_ty.clone(), sp)],
                            vec![],
                            void_ty.clone(),
                        )),
                        HirStmt::Let {
                            name: "v".to_string(),
                            def_id: v_def,
                            ty: ptr_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "vec_new".to_string(),
                                    DefId(8),
                                    Type::Error,
                                    sp,
                                )),
                                vec![HirExpr::Literal(Literal::Int(2))],
                                vec![],
                                ptr_ty.clone(),
                            )),
                            span: sp,
                        },
                        HirStmt::Assign {
                            def_id: v_def,
                            expr: HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "vec_push_grow".to_string(),
                                    DefId(9),
                                    Type::Error,
                                    sp,
                                )),
                                vec![
                                    HirExpr::Ident("v".to_string(), v_def, ptr_ty.clone(), sp),
                                    HirExpr::Literal(Literal::Int(10)),
                                ],
                                vec![],
                                ptr_ty.clone(),
                            ),
                            span: sp,
                        },
                    ],
                    expr: None,
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                span: sp,
            };
            let body = lowerer.lower_forge(&forge);
            // m still dropped via strmap_free
            assert_eq!(count_calls(&body, "strmap_free"), 1);
            // p and v each dropped once via __izel_auto_free; j was untracked by json_free_str
            assert_eq!(count_calls(&body, "__izel_auto_free"), 2);
        }

        // 3. Nominal <Shape>_drop passed to non-drop observer is still dropped at scope exit;
        //    passed to its own drop hook is untracked and not double-dropped.
        {
            let mut lowerer = MirLowerer::new();
            let guard_def = DefId(91200);
            lowerer.register_drop_hook(guard_def, "Guard_drop".to_string());
            let g1 = DefId(91201);
            let g2 = DefId(91202);
            let forge = HirForge {
                name: "nominal_drop_observer".to_string(),
                name_span: sp,
                def_id: DefId(91210),
                attributes: vec![],
                params: vec![],
                ret_type: void_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        HirStmt::Let {
                            name: "g1".to_string(),
                            def_id: g1,
                            ty: Type::Adt(guard_def),
                            init: Some(HirExpr::Literal(Literal::Int(1))),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "observe_guard".to_string(),
                                DefId(10),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Ident(
                                "g1".to_string(),
                                g1,
                                Type::Adt(guard_def),
                                sp,
                            )],
                            vec![],
                            void_ty.clone(),
                        )),
                        HirStmt::Let {
                            name: "g2".to_string(),
                            def_id: g2,
                            ty: Type::Adt(guard_def),
                            init: Some(HirExpr::Literal(Literal::Int(2))),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "Guard_drop".to_string(),
                                DefId(11),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Ident(
                                "g2".to_string(),
                                g2,
                                Type::Adt(guard_def),
                                sp,
                            )],
                            vec![],
                            void_ty.clone(),
                        )),
                    ],
                    expr: None,
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                span: sp,
            };
            let body = lowerer.lower_forge(&forge);
            // 1 explicit call for g2 + 1 automatic drop at scope exit for g1 = 2 total
            assert_eq!(count_calls(&body, "Guard_drop"), 2);
        }

        // 4. Branch-isolated drop tracking: given cond { free(s) } must not untrack s in outer scope.
        {
            let mut lowerer = MirLowerer::new();
            let s_def = DefId(91301);
            let forge = HirForge {
                name: "branch_isolated_drop".to_string(),
                name_span: sp,
                def_id: DefId(91310),
                attributes: vec![],
                params: vec![],
                ret_type: void_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        HirStmt::Let {
                            name: "s".to_string(),
                            def_id: s_def,
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "net_tcp_read".to_string(),
                                    DefId(12),
                                    Type::Error,
                                    sp,
                                )),
                                vec![
                                    HirExpr::Literal(Literal::Int(1)),
                                    HirExpr::Literal(Literal::Int(64)),
                                    HirExpr::Literal(Literal::Int(100)),
                                ],
                                vec![],
                                str_ty.clone(),
                            )),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Given {
                            cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                            then_block: HirBlock {
                                stmts: vec![HirStmt::Expr(HirExpr::Call(
                                    Box::new(HirExpr::Ident(
                                        "free".to_string(),
                                        DefId(13),
                                        Type::Error,
                                        sp,
                                    )),
                                    vec![HirExpr::Ident(
                                        "s".to_string(),
                                        s_def,
                                        str_ty.clone(),
                                        sp,
                                    )],
                                    vec![],
                                    void_ty.clone(),
                                ))],
                                expr: None,
                                span: sp,
                            },
                            else_expr: None,
                            ty: void_ty.clone(),
                        }),
                    ],
                    expr: None,
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                span: sp,
            };
            let body = lowerer.lower_forge(&forge);
            assert_eq!(count_calls(&body, "free"), 1);
            assert_eq!(count_calls(&body, "__izel_auto_free"), 0);
        }

        // 5. Nested temporary call drops + compound expressions in resolve_drop_fn_for_binding.
        {
            let mut lowerer = MirLowerer::new();
            let make_concat = |a: &str, b: &str| {
                HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "concat".to_string(),
                        DefId(1),
                        Type::Error,
                        sp,
                    )),
                    vec![
                        HirExpr::Literal(Literal::Str(a.to_string())),
                        HirExpr::Literal(Literal::Str(b.to_string())),
                    ],
                    vec![],
                    str_ty.clone(),
                )
            };
            let forge = HirForge {
                name: "nested_temp_and_compounds".to_string(),
                name_span: sp,
                def_id: DefId(91410),
                attributes: vec![],
                params: vec![],
                ret_type: void_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        // json_obj_wrap(json_kv_str("a", "b")) -> drops temp json_kv_str and outer wrapped
                        HirStmt::Let {
                            name: "wrapped".to_string(),
                            def_id: DefId(91401),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "json_obj_wrap".to_string(),
                                    DefId(20),
                                    Type::Error,
                                    sp,
                                )),
                                vec![HirExpr::Call(
                                    Box::new(HirExpr::Ident(
                                        "json_kv_str".to_string(),
                                        DefId(21),
                                        Type::Error,
                                        sp,
                                    )),
                                    vec![
                                        HirExpr::Literal(Literal::Str("a".to_string())),
                                        HirExpr::Literal(Literal::Str("b".to_string())),
                                    ],
                                    vec![],
                                    str_ty.clone(),
                                )],
                                vec![],
                                str_ty.clone(),
                            )),
                            span: sp,
                        },
                        // vec_push_grow(vec_new(2), 10) -> preserves arg 0 (no premature free)
                        HirStmt::Let {
                            name: "v".to_string(),
                            def_id: DefId(91402),
                            ty: ptr_ty.clone(),
                            init: Some(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "vec_push_grow".to_string(),
                                    DefId(22),
                                    Type::Error,
                                    sp,
                                )),
                                vec![
                                    HirExpr::Call(
                                        Box::new(HirExpr::Ident(
                                            "vec_new".to_string(),
                                            DefId(23),
                                            Type::Error,
                                            sp,
                                        )),
                                        vec![HirExpr::Literal(Literal::Int(2))],
                                        vec![],
                                        ptr_ty.clone(),
                                    ),
                                    HirExpr::Literal(Literal::Int(10)),
                                ],
                                vec![],
                                ptr_ty.clone(),
                            )),
                            span: sp,
                        },
                        // Block
                        HirStmt::Let {
                            name: "b".to_string(),
                            def_id: DefId(91403),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Block {
                                block: HirBlock {
                                    stmts: vec![],
                                    expr: Some(Box::new(make_concat("b1", "b2"))),
                                    span: sp,
                                },
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        // Zone
                        HirStmt::Let {
                            name: "z".to_string(),
                            def_id: DefId(91404),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Zone {
                                name: "z".to_string(),
                                body: HirBlock {
                                    stmts: vec![],
                                    expr: Some(Box::new(make_concat("z1", "z2"))),
                                    span: sp,
                                },
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        // Given (then + else)
                        HirStmt::Let {
                            name: "g".to_string(),
                            def_id: DefId(91405),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Given {
                                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                                then_block: HirBlock {
                                    stmts: vec![],
                                    expr: Some(Box::new(make_concat("t1", "t2"))),
                                    span: sp,
                                },
                                else_expr: Some(Box::new(make_concat("e1", "e2"))),
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        // Branch
                        HirStmt::Let {
                            name: "br".to_string(),
                            def_id: DefId(91406),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Branch {
                                target: Box::new(HirExpr::Literal(Literal::Int(0))),
                                arms: vec![HirArm {
                                    pattern: Pattern::Wildcard,
                                    bindings: vec![],
                                    guard: None,
                                    body: make_concat("r1", "r2"),
                                }],
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        // free(vec_new(2)) -> consumed arg 0 temp is NOT double-dropped
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "free".to_string(),
                                DefId(24),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "vec_new".to_string(),
                                    DefId(25),
                                    Type::Error,
                                    sp,
                                )),
                                vec![HirExpr::Literal(Literal::Int(2))],
                                vec![],
                                ptr_ty.clone(),
                            )],
                            vec![],
                            void_ty.clone(),
                        )),
                        // unused i32 ensures no panic on non-allocating expr
                        HirStmt::Let {
                            name: "n".to_string(),
                            def_id: DefId(91407),
                            ty: i32_ty.clone(),
                            init: Some(HirExpr::Literal(Literal::Int(0))),
                            span: sp,
                        },
                    ],
                    expr: None,
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                span: sp,
            };
            let body = lowerer.lower_forge(&forge);
            // wrapped temp + wrapped + v + b + z + g + br = 7 auto-frees
            assert_eq!(count_calls(&body, "__izel_auto_free"), 7);
        }

        // 7. Compound binding fallthrough branches + nested Call arg returning Void / non-Ident callee.
        {
            let mut lowerer = MirLowerer::new();
            let make_c = || {
                HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "concat".to_string(),
                        DefId(20),
                        Type::Error,
                        sp,
                    )),
                    vec![
                        HirExpr::Literal(Literal::Str("a".to_string())),
                        HirExpr::Literal(Literal::Str("b".to_string())),
                    ],
                    vec![],
                    str_ty.clone(),
                )
            };
            let f_cov = HirForge {
                name: "track_a_cov_fallthrough".to_string(),
                def_id: DefId(91500),
                params: vec![],
                ret_type: i32_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        HirStmt::Let {
                            name: "blk_none".to_string(),
                            def_id: DefId(91501),
                            ty: i32_ty.clone(),
                            init: Some(HirExpr::Block {
                                block: HirBlock {
                                    stmts: vec![],
                                    expr: Some(Box::new(HirExpr::Literal(Literal::Int(1)))),
                                    span: sp,
                                },
                                ty: i32_ty.clone(),
                            }),
                            span: sp,
                        },
                        HirStmt::Let {
                            name: "given_else_alloc".to_string(),
                            def_id: DefId(91502),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Given {
                                cond: Box::new(HirExpr::Literal(Literal::Bool(false))),
                                then_block: HirBlock {
                                    stmts: vec![],
                                    expr: Some(Box::new(HirExpr::Literal(Literal::Str(
                                        "a".to_string(),
                                    )))),
                                    span: sp,
                                },
                                else_expr: Some(Box::new(make_c())),
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        HirStmt::Let {
                            name: "given_none".to_string(),
                            def_id: DefId(91504),
                            ty: i32_ty.clone(),
                            init: Some(HirExpr::Given {
                                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                                then_block: HirBlock {
                                    stmts: vec![],
                                    expr: Some(Box::new(HirExpr::Literal(Literal::Int(1)))),
                                    span: sp,
                                },
                                else_expr: Some(Box::new(HirExpr::Literal(Literal::Int(2)))),
                                ty: i32_ty.clone(),
                            }),
                            span: sp,
                        },
                        HirStmt::Let {
                            name: "branch_second".to_string(),
                            def_id: DefId(91505),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Branch {
                                target: Box::new(HirExpr::Literal(Literal::Int(1))),
                                arms: vec![
                                    HirArm {
                                        pattern: Pattern::Literal(Literal::Int(0)),
                                        bindings: vec![],
                                        guard: None,
                                        body: HirExpr::Literal(Literal::Str("x".to_string())),
                                    },
                                    HirArm {
                                        pattern: Pattern::Wildcard,
                                        bindings: vec![],
                                        guard: None,
                                        body: make_c(),
                                    },
                                ],
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "sink".to_string(),
                                DefId(91507),
                                void_ty.clone(),
                                sp,
                            )),
                            vec![
                                HirExpr::Call(
                                    Box::new(HirExpr::Ident(
                                        "json_kv_str".to_string(),
                                        DefId(91508),
                                        void_ty.clone(),
                                        sp,
                                    )),
                                    vec![],
                                    vec![],
                                    void_ty.clone(),
                                ),
                                HirExpr::Call(
                                    Box::new(HirExpr::Literal(Literal::Int(0))),
                                    vec![],
                                    vec![],
                                    i32_ty.clone(),
                                ),
                            ],
                            vec![],
                            void_ty.clone(),
                        )),
                    ],
                    expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                attributes: vec![],
                name_span: sp,
                span: sp,
            };
            let b_cov = lowerer.lower_forge(&f_cov);
            let mut l2 = MirLowerer::new();
            let f_cov2 = HirForge {
                name: "track_a_cov_none_branches".to_string(),
                def_id: DefId(91520),
                params: vec![],
                ret_type: i32_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        HirStmt::Let {
                            name: "g_empty".to_string(),
                            def_id: DefId(91521),
                            ty: void_ty.clone(),
                            init: Some(HirExpr::Given {
                                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                                then_block: HirBlock {
                                    stmts: vec![],
                                    expr: None,
                                    span: sp,
                                },
                                else_expr: None,
                                ty: void_ty.clone(),
                            }),
                            span: sp,
                        },
                        HirStmt::Let {
                            name: "br_none".to_string(),
                            def_id: DefId(91522),
                            ty: i32_ty.clone(),
                            init: Some(HirExpr::Branch {
                                target: Box::new(HirExpr::Literal(Literal::Int(0))),
                                arms: vec![HirArm {
                                    pattern: Pattern::Wildcard,
                                    bindings: vec![],
                                    guard: None,
                                    body: HirExpr::Literal(Literal::Int(42)),
                                }],
                                ty: i32_ty.clone(),
                            }),
                            span: sp,
                        },
                    ],
                    expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                attributes: vec![],
                name_span: sp,
                span: sp,
            };
            let _ = l2.lower_forge(&f_cov2);
            // Mixed static-literal / heap-alloc arms must NOT unsafely emit __izel_auto_free
            assert_eq!(count_calls(&b_cov, "__izel_auto_free"), 0);

            // Uniform heap-alloc arms in Given & Branch + block-yielded let + discarded Expr + Let overwrite + zone early exit
            let mut l3 = MirLowerer::new();
            let make_c3 = || {
                HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "concat".to_string(),
                        DefId(91550),
                        str_ty.clone(),
                        sp,
                    )),
                    vec![
                        HirExpr::Literal(Literal::Str("a".to_string())),
                        HirExpr::Literal(Literal::Str("b".to_string())),
                    ],
                    vec![],
                    str_ty.clone(),
                )
            };
            let f_uniform = HirForge {
                name: "track_a_uniform_and_zone_exits".to_string(),
                def_id: DefId(91551),
                params: vec![],
                ret_type: i32_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        // Uniform Given arms -> tracked
                        HirStmt::Let {
                            name: "g_both".to_string(),
                            def_id: DefId(91552),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Given {
                                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                                then_block: HirBlock {
                                    stmts: vec![],
                                    expr: Some(Box::new(make_c3())),
                                    span: sp,
                                },
                                else_expr: Some(Box::new(make_c3())),
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        // Uniform Branch arms -> tracked
                        HirStmt::Let {
                            name: "br_both".to_string(),
                            def_id: DefId(91553),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Branch {
                                target: Box::new(HirExpr::Literal(Literal::Int(1))),
                                arms: vec![
                                    HirArm {
                                        pattern: Pattern::Literal(Literal::Int(0)),
                                        bindings: vec![],
                                        guard: None,
                                        body: make_c3(),
                                    },
                                    HirArm {
                                        pattern: Pattern::Wildcard,
                                        bindings: vec![],
                                        guard: None,
                                        body: make_c3(),
                                    },
                                ],
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        // Block-yielded inner let -> drop ownership transferred to outer binding
                        HirStmt::Let {
                            name: "yielded".to_string(),
                            def_id: DefId(91554),
                            ty: str_ty.clone(),
                            init: Some(HirExpr::Block {
                                block: HirBlock {
                                    stmts: vec![HirStmt::Let {
                                        name: "inner".to_string(),
                                        def_id: DefId(91555),
                                        ty: str_ty.clone(),
                                        init: Some(make_c3()),
                                        span: sp,
                                    }],
                                    expr: Some(Box::new(HirExpr::Ident(
                                        "inner".to_string(),
                                        DefId(91555),
                                        str_ty.clone(),
                                        sp,
                                    ))),
                                    span: sp,
                                },
                                ty: str_ty.clone(),
                            }),
                            span: sp,
                        },
                        // Overwrite existing DefId via Let -> old value dropped
                        HirStmt::Let {
                            name: "yielded".to_string(),
                            def_id: DefId(91554),
                            ty: str_ty.clone(),
                            init: Some(make_c3()),
                            span: sp,
                        },
                        // Discarded allocating call statement -> immediately dropped
                        HirStmt::Expr(make_c3()),
                        // Inner-scope alias of outer owned binding must NOT free outer early
                        HirStmt::Expr(HirExpr::Block {
                            block: HirBlock {
                                stmts: vec![HirStmt::Let {
                                    name: "alias_outer".to_string(),
                                    def_id: DefId(91556),
                                    ty: str_ty.clone(),
                                    init: Some(HirExpr::Ident(
                                        "g_both".to_string(),
                                        DefId(91552),
                                        str_ty.clone(),
                                        sp,
                                    )),
                                    span: sp,
                                }],
                                expr: None,
                                span: sp,
                            },
                            ty: void_ty.clone(),
                        }),
                        // Short-circuit And/Or with allocating RHS block
                        HirStmt::Expr(HirExpr::Binary(
                            BinaryOp::And,
                            Box::new(HirExpr::Literal(Literal::Bool(true))),
                            Box::new(HirExpr::Block {
                                block: HirBlock {
                                    stmts: vec![HirStmt::Let {
                                        name: "and_tmp_s".to_string(),
                                        def_id: DefId(91557),
                                        ty: str_ty.clone(),
                                        init: Some(make_c3()),
                                        span: sp,
                                    }],
                                    expr: Some(Box::new(HirExpr::Literal(Literal::Bool(true)))),
                                    span: sp,
                                },
                                ty: Type::Prim(PrimType::Bool),
                            }),
                            Type::Prim(PrimType::Bool),
                        )),
                        // Zone with early return -> ZoneExit emitted
                        HirStmt::Expr(HirExpr::Zone {
                            name: "z_ret".to_string(),
                            body: HirBlock {
                                stmts: vec![HirStmt::Expr(HirExpr::Return(Some(Box::new(
                                    HirExpr::Literal(Literal::Int(7)),
                                ))))],
                                expr: None,
                                span: sp,
                            },
                            ty: i32_ty.clone(),
                        }),
                    ],
                    expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                attributes: vec![],
                name_span: sp,
                span: sp,
            };
            let b_uni = l3.lower_forge(&f_uniform);
            assert!(count_calls(&b_uni, "__izel_auto_free") >= 5);
            let has_zone_exit = b_uni.blocks.node_weights().any(|bb| {
                bb.instructions
                    .iter()
                    .any(|ins| matches!(ins, Instruction::ZoneExit(z) if z == "z_ret"))
            });
            assert!(has_zone_exit);
        }

        // 6. Close remaining 5 branches (L525 F, L537 F, L1084 F, L1151 F, L1176 idx!=0)
        {
            let mut lowerer = MirLowerer::new();
            let res_adt = DefId(91601);
            let other_adt = DefId(91602);
            lowerer.register_drop_hook(res_adt, "Res_drop".to_string());
            let a_def = DefId(91610);
            let b_def = DefId(91611);
            let o_def = DefId(91612);
            let f_edge = HirForge {
                name: "track_a_five_edges".to_string(),
                def_id: DefId(91620),
                params: vec![],
                ret_type: void_ty.clone(),
                body: Some(HirBlock {
                    stmts: vec![
                        HirStmt::Let {
                            name: "a".to_string(),
                            def_id: a_def,
                            ty: i32_ty.clone(),
                            init: Some(HirExpr::Literal(Literal::Int(1))),
                            span: sp,
                        },
                        HirStmt::Let {
                            name: "b".to_string(),
                            def_id: b_def,
                            ty: i32_ty.clone(),
                            init: Some(HirExpr::Literal(Literal::Int(2))),
                            span: sp,
                        },
                        // L525 F: assign Ident with src_def_id != def_id
                        HirStmt::Assign {
                            def_id: a_def,
                            expr: HirExpr::Ident("b".to_string(), b_def, i32_ty.clone(), sp),
                            span: sp,
                        },
                        // L537 F: assign vec_push_grow(b, 1) where arg0 != a_def
                        HirStmt::Assign {
                            def_id: a_def,
                            expr: HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "vec_push_grow".to_string(),
                                    DefId(91690),
                                    Type::Error,
                                    sp,
                                )),
                                vec![
                                    HirExpr::Ident("b".to_string(), b_def, i32_ty.clone(), sp),
                                    HirExpr::Literal(Literal::Int(1)),
                                ],
                                vec![],
                                i32_ty.clone(),
                            ),
                            span: sp,
                        },
                        // L1084 F: call with non-allocating Call argument
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "sink".to_string(),
                                DefId(91691),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "plain_fn".to_string(),
                                    DefId(91692),
                                    Type::Error,
                                    sp,
                                )),
                                vec![],
                                vec![],
                                i32_ty.clone(),
                            )],
                            vec![],
                            void_ty.clone(),
                        )),
                        // L1151 F: call registered drop hook Res_drop with mismatched Adt(other_adt)
                        HirStmt::Let {
                            name: "o".to_string(),
                            def_id: o_def,
                            ty: Type::Adt(other_adt),
                            init: Some(HirExpr::Literal(Literal::Int(0))),
                            span: sp,
                        },
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "Res_drop".to_string(),
                                DefId(91693),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Ident(
                                "o".to_string(),
                                o_def,
                                Type::Adt(other_adt),
                                sp,
                            )],
                            vec![],
                            void_ty.clone(),
                        )),
                        // L1176 idx != 0: vec_push_grow(b, vec_new()) with temp alloc at idx 1
                        HirStmt::Expr(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "vec_push_grow".to_string(),
                                DefId(91690),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Ident("b".to_string(), b_def, i32_ty.clone(), sp),
                                HirExpr::Call(
                                    Box::new(HirExpr::Ident(
                                        "vec_new".to_string(),
                                        DefId(91694),
                                        Type::Error,
                                        sp,
                                    )),
                                    vec![HirExpr::Literal(Literal::Int(2))],
                                    vec![],
                                    ptr_ty.clone(),
                                ),
                            ],
                            vec![],
                            ptr_ty.clone(),
                        )),
                    ],
                    expr: None,
                    span: sp,
                }),
                requires: vec![],
                ensures: vec![],
                attributes: vec![],
                name_span: sp,
                span: sp,
            };
            let b_edge = lowerer.lower_forge(&f_edge);
            assert!(count_calls(&b_edge, "__izel_auto_free") >= 1);
        }
    }

    #[test]
    fn test_v100_unit_fix_wave3_given_mismatch_and_expr_drop() {
        use izel_parser::ast::Literal;

        let sp = Span::dummy();
        let str_ty = Type::Prim(PrimType::Str);

        let mk_call = |name: &str, args: Vec<HirExpr>| {
            HirExpr::Call(
                Box::new(HirExpr::Ident(name.into(), DefId(0), Type::Error, sp)),
                args,
                vec![],
                str_ty.clone(),
            )
        };
        let mk_concat = |a: &str, b: &str| {
            mk_call(
                "concat",
                vec![
                    HirExpr::Literal(Literal::Str(a.into())),
                    HirExpr::Literal(Literal::Str(b.into())),
                ],
            )
        };
        let mk_zone_new = || mk_call("zone_new", vec![HirExpr::Literal(Literal::Int(64))]);

        let given_mismatch = HirExpr::Given {
            cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
            then_block: HirBlock {
                stmts: vec![],
                expr: Some(Box::new(mk_concat("a", "b"))),
                span: sp,
            },
            else_expr: Some(Box::new(mk_zone_new())),
            ty: str_ty.clone(),
        };

        let given_same_stmt = HirExpr::Given {
            cond: Box::new(HirExpr::Literal(Literal::Bool(false))),
            then_block: HirBlock {
                stmts: vec![],
                expr: Some(Box::new(mk_concat("x", "y"))),
                span: sp,
            },
            else_expr: Some(Box::new(mk_concat("z", "w"))),
            ty: str_ty.clone(),
        };

        let blk_discarded = HirExpr::Block {
            block: HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "tmp_blk".into(),
                    def_id: DefId(921),
                    ty: str_ty.clone(),
                    init: Some(mk_concat("p", "q")),
                    span: sp,
                }],
                expr: Some(Box::new(HirExpr::Ident(
                    "tmp_blk".into(),
                    DefId(921),
                    str_ty.clone(),
                    sp,
                ))),
                span: sp,
            },
            ty: str_ty.clone(),
        };

        let arg_blk = HirExpr::Block {
            block: HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "arg_tmp".into(),
                    def_id: DefId(922),
                    ty: str_ty.clone(),
                    init: Some(mk_concat("r", "s")),
                    span: sp,
                }],
                expr: Some(Box::new(HirExpr::Ident(
                    "arg_tmp".into(),
                    DefId(922),
                    str_ty.clone(),
                    sp,
                ))),
                span: sp,
            },
            ty: str_ty.clone(),
        };

        let call_with_arg_blk = mk_call("println", vec![arg_blk]);

        let zone_early_ret = HirExpr::Zone {
            name: "u_scratch".into(),
            body: HirBlock {
                stmts: vec![HirStmt::Expr(HirExpr::Return(None))],
                expr: None,
                span: sp,
            },
            ty: Type::Prim(PrimType::Void),
        };

        let f = HirForge {
            name: "unit_fw3_cov".into(),
            def_id: DefId(920),
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "mismatched".into(),
                        def_id: DefId(923),
                        ty: str_ty,
                        init: Some(given_mismatch),
                        span: sp,
                    },
                    HirStmt::Expr(given_same_stmt),
                    HirStmt::Expr(blk_discarded),
                    HirStmt::Expr(call_with_arg_blk),
                    HirStmt::Expr(zone_early_ret),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };

        let mut lowerer = MirLowerer::new();
        let body = lowerer.lower_forge(&f);
        let auto_frees: usize = body
            .blocks
            .node_weights()
            .flat_map(|b| b.instructions.iter())
            .filter(|i| matches!(i, Instruction::Call(_, n, _) if n == "__izel_auto_free"))
            .count();
        assert_eq!(auto_frees, 3);
    }

    #[test]
    fn test_fix_wave4_branch_drop_intersect_and_binary_temp_drops() {
        use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirStmt};
        use izel_parser::ast::{BinaryOp, Literal, Pattern};
        use izel_resolve::DefId;
        use izel_span::{BytePos, SourceId, Span};
        use izel_typeck::type_system::{PrimType, Type};

        let sp = Span::new(BytePos(0), BytePos(1), SourceId(0));
        let str_ty = Type::Prim(PrimType::Str);
        let int_ty = Type::Prim(PrimType::I32);
        let bool_ty = Type::Prim(PrimType::Bool);

        let mk_concat = |a: &str, b: &str| {
            HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "str_concat".into(),
                    DefId(930),
                    Type::Error,
                    sp,
                )),
                vec![
                    HirExpr::Literal(Literal::Str(a.into())),
                    HirExpr::Literal(Literal::Str(b.into())),
                ],
                vec![],
                str_ty.clone(),
            )
        };
        let mk_zone_new = || {
            HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "zone_new".into(),
                    DefId(931),
                    Type::Error,
                    sp,
                )),
                vec![HirExpr::Literal(Literal::Int(64))],
                vec![],
                int_ty.clone(),
            )
        };
        let mk_str_free = |def_id: DefId| {
            HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "str_free".into(),
                    DefId(932),
                    Type::Error,
                    sp,
                )),
                vec![HirExpr::Ident("outer_s".into(), def_id, str_ty.clone(), sp)],
                vec![],
                Type::Prim(PrimType::Void),
            )
        };

        // 1. P0 regression: outer tracked local freed in arm 0, live in arm 1 -> no double-free after branch
        let branch_intersect = HirExpr::Branch {
            target: Box::new(HirExpr::Literal(Literal::Int(1))),
            arms: vec![
                HirArm {
                    pattern: Pattern::Literal(Literal::Int(1)),
                    bindings: vec![],
                    guard: None,
                    body: mk_str_free(DefId(940)),
                },
                HirArm {
                    pattern: Pattern::Wildcard,
                    bindings: vec![],
                    guard: None,
                    body: HirExpr::Literal(Literal::Int(0)),
                },
            ],
            ty: Type::Prim(PrimType::Void),
        };

        // 2. Branch yielding same auto-drop fn across arms -> propagates last_yielded_drop to let binding
        let branch_same_df = HirExpr::Branch {
            target: Box::new(HirExpr::Literal(Literal::Int(1))),
            arms: vec![
                HirArm {
                    pattern: Pattern::Literal(Literal::Int(1)),
                    bindings: vec![],
                    guard: None,
                    body: mk_concat("a", "b"),
                },
                HirArm {
                    pattern: Pattern::Wildcard,
                    bindings: vec![],
                    guard: None,
                    body: mk_concat("c", "d"),
                },
            ],
            ty: str_ty.clone(),
        };

        // 3. Branch yielding mismatched drop fns -> resets branch_df to None
        let branch_mismatch_df = HirExpr::Branch {
            target: Box::new(HirExpr::Literal(Literal::Int(1))),
            arms: vec![
                HirArm {
                    pattern: Pattern::Literal(Literal::Int(1)),
                    bindings: vec![],
                    guard: None,
                    body: mk_concat("e", "f"),
                },
                HirArm {
                    pattern: Pattern::Wildcard,
                    bindings: vec![],
                    guard: None,
                    body: mk_zone_new(),
                },
            ],
            ty: str_ty.clone(),
        };

        // 4. Branch where arm 0 yields None and arm 1 yields owned -> branch_df_valid stays false
        let branch_none_then_owned = HirExpr::Branch {
            target: Box::new(HirExpr::Literal(Literal::Int(1))),
            arms: vec![
                HirArm {
                    pattern: Pattern::Literal(Literal::Int(1)),
                    bindings: vec![],
                    guard: None,
                    body: HirExpr::Literal(Literal::Str("lit".into())),
                },
                HirArm {
                    pattern: Pattern::Wildcard,
                    bindings: vec![],
                    guard: None,
                    body: mk_concat("g", "h"),
                },
            ],
            ty: str_ty.clone(),
        };

        // 5. Binary temp drops: left-only, right-only, and both-sides owned temps
        let bin_left = HirExpr::Binary(
            BinaryOp::Eq,
            Box::new(HirExpr::Block {
                block: HirBlock {
                    stmts: vec![HirStmt::Let {
                        name: "tmp_l".into(),
                        def_id: DefId(948),
                        ty: str_ty.clone(),
                        init: Some(mk_concat("l", "1")),
                        span: sp,
                    }],
                    expr: Some(Box::new(HirExpr::Ident(
                        "tmp_l".into(),
                        DefId(948),
                        str_ty.clone(),
                        sp,
                    ))),
                    span: sp,
                },
                ty: str_ty.clone(),
            }),
            Box::new(HirExpr::Literal(Literal::Str("l1".into()))),
            bool_ty.clone(),
        );
        let bin_right = HirExpr::Binary(
            BinaryOp::Eq,
            Box::new(HirExpr::Literal(Literal::Str("r1".into()))),
            Box::new(mk_concat("r", "1")),
            bool_ty.clone(),
        );
        let bin_both = HirExpr::Binary(
            BinaryOp::Eq,
            Box::new(mk_concat("b", "1")),
            Box::new(mk_concat("b", "2")),
            bool_ty.clone(),
        );

        let forge = HirForge {
            name: "fw4_branch_and_bin".into(),
            def_id: DefId(949),
            params: vec![],
            ret_type: int_ty,
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "outer_s".into(),
                        def_id: DefId(940),
                        ty: str_ty.clone(),
                        init: Some(mk_concat("o", "s")),
                        span: sp,
                    },
                    HirStmt::Expr(branch_intersect),
                    HirStmt::Let {
                        name: "b_same".into(),
                        def_id: DefId(941),
                        ty: str_ty.clone(),
                        init: Some(branch_same_df),
                        span: sp,
                    },
                    HirStmt::Expr(branch_mismatch_df),
                    HirStmt::Expr(branch_none_then_owned),
                    HirStmt::Expr(bin_left),
                    HirStmt::Expr(bin_right),
                    HirStmt::Expr(bin_both),
                ],
                expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };

        let mut lowerer = MirLowerer::new();
        let mir = lowerer.lower_forge(&forge);
        let auto_frees: usize = mir
            .blocks
            .node_weights()
            .flat_map(|b| b.instructions.iter())
            .filter(|i| matches!(i, Instruction::Call(_, n, _) if n == "__izel_auto_free"))
            .count();
        // b_same (1) + bin_left (1) + bin_right (1) + bin_both (2) = 5 auto frees;
        // outer_s must NOT be auto-freed after branch_intersect (no double-free!)
        assert_eq!(
            auto_frees, 5,
            "expected 5 __izel_auto_free calls, got {auto_frees}"
        );
        // Also cover all remaining peek_drop_fn_for_expr early-return paths
        assert!(lowerer
            .peek_drop_fn_for_expr(&HirExpr::Given {
                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: Some(Box::new(HirExpr::Literal(Literal::Int(1)))),
                    span: sp,
                },
                else_expr: Some(Box::new(HirExpr::Literal(Literal::Int(2)))),
                ty: Type::Error,
            })
            .is_none());
        assert!(lowerer
            .peek_drop_fn_for_expr(&HirExpr::Given {
                cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                then_block: HirBlock {
                    stmts: vec![],
                    expr: Some(Box::new(mk_concat("t", "1"))),
                    span: sp,
                },
                else_expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                ty: Type::Error,
            })
            .is_none());
        assert!(lowerer
            .peek_drop_fn_for_expr(&HirExpr::Branch {
                target: Box::new(HirExpr::Literal(Literal::Int(0))),
                arms: vec![],
                ty: Type::Error,
            })
            .is_none());
        assert!(lowerer
            .peek_drop_fn_for_expr(&HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "non_alloc_fn".into(),
                    DefId(947),
                    str_ty.clone(),
                    sp,
                )),
                vec![],
                vec![],
                str_ty.clone(),
            ))
            .is_none());
        assert!(lowerer
            .peek_drop_fn_for_expr(&HirExpr::Call(
                Box::new(HirExpr::Literal(Literal::Int(0))),
                vec![],
                vec![],
                str_ty.clone(),
            ))
            .is_none());
    }
}
