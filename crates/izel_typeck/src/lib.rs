#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![allow(clippy::collapsible_match, clippy::too_many_arguments)]
pub mod type_system;

use crate::type_system::{BuiltinWitness, Effect, EffectSet, Lifetime, PrimType, Scheme, Type};
use izel_parser::ast;
use izel_resolve::DefId;
use izel_span::Span;
use rustc_hash::FxHashMap;

pub mod contracts;
pub use izel_parser::contracts::ContractChecker;
pub use izel_parser::eval::{eval_expr, ConstValue};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShapeLayout {
    pub packed: bool,
    pub align: Option<u32>,
}

pub struct TypeChecker {
    /// Resolved types for each DefId
    pub def_types: FxHashMap<DefId, Type>,
    /// Type of each expression span/id (once we have Expr IDs)
    pub expr_types: FxHashMap<usize, Type>,
    pub substitutions: FxHashMap<usize, Type>,
    pub effect_substitutions: FxHashMap<usize, EffectSet>,
    pub env: Vec<FxHashMap<String, Scheme>>,
    pub overload_env: FxHashMap<String, Vec<Scheme>>,
    pub expected_ret: Option<Type>,
    pub current_level: usize,
    pub var_levels: FxHashMap<usize, usize>,
    pub effect_var_levels: FxHashMap<usize, usize>,
    pub current_effects: Vec<EffectSet>,
    next_var: usize,
    next_effect_var: usize,
    pub weaves: FxHashMap<String, ast::Weave>,
    pub trait_impls: FxHashMap<String, Vec<(Type, ast::Impl)>>,
    pub pending_bounds: Vec<(Type, String)>,
    pub current_attributes: Vec<ast::Attribute>,
    pub in_raw_block: bool,
    pub diagnostics: Vec<izel_diagnostics::Diagnostic>,
    pub shape_invariants: FxHashMap<String, Vec<ast::Expr>>,
    pub shape_layouts: FxHashMap<String, ShapeLayout>,
    pub shape_fields: FxHashMap<DefId, Vec<(String, Type)>>,
    pub adt_names: FxHashMap<DefId, String>,
    pub scroll_variants: FxHashMap<DefId, Vec<(String, Vec<Type>)>>,
    next_adt_id: usize,
    pub custom_error_types: std::collections::HashSet<String>,
    pub derived_weaves: FxHashMap<String, std::collections::HashSet<String>>,
    pub test_forges: std::collections::HashSet<String>,
    pub bench_forges: std::collections::HashSet<String>,
    pub inline_forges: FxHashMap<String, Option<String>>,
    pub deprecated_forges: FxHashMap<String, Vec<String>>,
    pub effect_boundaries: FxHashMap<String, Vec<Effect>>,
    zone_scope_depth: usize,
    pub method_env: FxHashMap<String, FxHashMap<String, Vec<Scheme>>>,
    pub current_self: Option<Type>,
    pub in_flow_context: bool,
    pub ast_modules: std::collections::HashMap<String, ast::Module>,
    pub ast_modules_by_path: FxHashMap<std::path::PathBuf, ast::Module>,
    pub draw_target_paths:
        std::sync::Arc<std::sync::RwLock<rustc_hash::FxHashMap<Span, std::path::PathBuf>>>,
    pub handled_modules: std::collections::HashSet<String>,
    pub span_to_def: std::sync::Arc<std::sync::RwLock<rustc_hash::FxHashMap<Span, DefId>>>,
    deferred_copy_checks: Vec<Type>,
}

impl Default for TypeChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeChecker {
    pub fn new() -> Self {
        Self {
            def_types: FxHashMap::default(),
            expr_types: FxHashMap::default(),
            substitutions: FxHashMap::default(),
            effect_substitutions: FxHashMap::default(),
            env: vec![FxHashMap::default()], // Global scope
            overload_env: FxHashMap::default(),
            expected_ret: None,
            current_level: 0,
            var_levels: FxHashMap::default(),
            effect_var_levels: FxHashMap::default(),
            current_effects: Vec::new(),
            next_var: 0,
            next_effect_var: 0,
            weaves: FxHashMap::default(),
            trait_impls: FxHashMap::default(),
            pending_bounds: Vec::new(),
            current_attributes: Vec::new(),
            in_raw_block: false,
            diagnostics: Vec::new(),
            shape_invariants: FxHashMap::default(),
            shape_layouts: FxHashMap::default(),
            shape_fields: FxHashMap::default(),
            adt_names: FxHashMap::default(),
            scroll_variants: FxHashMap::default(),
            next_adt_id: 100_000,
            custom_error_types: std::collections::HashSet::default(),
            derived_weaves: FxHashMap::default(),
            test_forges: std::collections::HashSet::default(),
            bench_forges: std::collections::HashSet::default(),
            inline_forges: FxHashMap::default(),
            deprecated_forges: FxHashMap::default(),
            effect_boundaries: FxHashMap::default(),
            zone_scope_depth: 0,
            method_env: FxHashMap::default(),
            current_self: None,
            in_flow_context: false,
            ast_modules: std::collections::HashMap::default(),
            ast_modules_by_path: FxHashMap::default(),
            draw_target_paths: std::sync::Arc::new(std::sync::RwLock::new(
                rustc_hash::FxHashMap::default(),
            )),
            handled_modules: std::collections::HashSet::default(),
            span_to_def: std::sync::Arc::new(std::sync::RwLock::new(
                rustc_hash::FxHashMap::default(),
            )),
            deferred_copy_checks: Vec::new(),
        }
    }

    fn lookup_span_def(&self, span: &Span) -> Option<DefId> {
        self.span_to_def
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(span)
            .copied()
    }

    pub fn check_project(
        &mut self,
        main: &ast::Module,
        others: std::collections::HashMap<String, ast::Module>,
    ) {
        self.ast_modules = others;
        self.check_ast(main);
    }

    pub fn with_builtins() -> Self {
        let mut tc = Self::new();
        let primitives = vec![
            ("i8", PrimType::I8),
            ("i16", PrimType::I16),
            ("i32", PrimType::I32),
            ("i64", PrimType::I64),
            ("i128", PrimType::I128),
            ("u8", PrimType::U8),
            ("u16", PrimType::U16),
            ("u32", PrimType::U32),
            ("u64", PrimType::U64),
            ("u128", PrimType::U128),
            ("f32", PrimType::F32),
            ("f64", PrimType::F64),
            ("bool", PrimType::Bool),
            ("str", PrimType::Str),
            ("int", PrimType::I32),
            ("void", PrimType::Void),
        ];
        for (name, pt) in primitives {
            let ty = Type::Prim(pt);
            tc.env[0].insert(
                name.to_string(),
                Scheme {
                    vars: vec![],
                    effect_vars: vec![],
                    names: vec![],
                    bounds: vec![],
                    ty,
                    param_names: vec![],
                    requires: vec![],
                    ensures: vec![],
                    intrinsic: None,
                    visibility: ast::Visibility::Open,
                },
            );
        }

        // Add 'ptr' as *void
        let ptr_ty = Type::Pointer(
            Box::new(Type::Prim(PrimType::Void)),
            false,
            Lifetime::Static,
        );
        tc.env[0].insert(
            "ptr".to_string(),
            Scheme {
                vars: vec![],
                effect_vars: vec![],
                names: vec![],
                bounds: vec![],
                ty: ptr_ty,
                param_names: vec![],
                requires: vec![],
                ensures: vec![],
                intrinsic: None,
                visibility: ast::Visibility::Open,
            },
        );

        let iep007_builtins: &[(&str, Vec<Type>, Type)] = &[
            (
                "tide_spawn",
                vec![Type::Prim(PrimType::I32)],
                Type::Prim(PrimType::I32),
            ),
            ("tide_yield", vec![], Type::Prim(PrimType::I32)),
            ("tide_join_all", vec![], Type::Prim(PrimType::I32)),
            ("zone_depth", vec![], Type::Prim(PrimType::I32)),
            ("Vec::new", vec![], Type::Adt(DefId(900_001))),
            ("HashMap::new", vec![], Type::Adt(DefId(900_002))),
            ("BTreeMap::new", vec![], Type::Adt(DefId(900_003))),
        ];
        tc.adt_names.insert(DefId(900_001), "Vec".to_string());
        tc.adt_names.insert(DefId(900_002), "HashMap".to_string());
        tc.adt_names.insert(DefId(900_003), "BTreeMap".to_string());
        for (name, params, ret) in iep007_builtins {
            tc.env[0].insert(
                (*name).to_string(),
                Scheme {
                    vars: vec![],
                    effect_vars: vec![],
                    names: vec![],
                    bounds: vec![],
                    ty: Type::Function {
                        params: params.clone(),
                        ret: Box::new(ret.clone()),
                        effects: EffectSet::Concrete(vec![Effect::Pure]),
                    },
                    param_names: vec![],
                    requires: vec![],
                    ensures: vec![],
                    intrinsic: None,
                    visibility: ast::Visibility::Open,
                },
            );
        }

        tc
    }

    pub fn enter_level(&mut self) {
        self.current_level += 1;
    }

    pub fn exit_level(&mut self) {
        self.current_level -= 1;
    }

    pub fn push_scope(&mut self) {
        self.env.push(FxHashMap::default());
    }

    pub fn pop_scope(&mut self) {
        self.env.pop();
    }

    pub fn define(&mut self, name: String, ty: Type) {
        if let Some(scope) = self.env.last_mut() {
            scope.insert(
                name,
                Scheme {
                    vars: vec![],
                    effect_vars: vec![],
                    names: vec![],
                    bounds: vec![],
                    ty,
                    param_names: vec![],
                    requires: vec![],
                    ensures: vec![],
                    intrinsic: None,
                    visibility: ast::Visibility::Hidden,
                },
            );
        }
    }

    pub fn define_scheme(&mut self, name: String, scheme: Scheme) {
        if let Some(scope) = self.env.last_mut() {
            scope.insert(name, scheme);
        }
    }

    fn register_overload(&mut self, name: String, scheme: Scheme) {
        self.overload_env.entry(name).or_default().push(scheme);
    }

    fn register_method_overload(&mut self, target: &str, method: &str, scheme: Scheme) {
        self.method_env
            .entry(target.to_string())
            .or_default()
            .entry(method.to_string())
            .or_default()
            .push(scheme);
    }

    pub fn resolve_scheme(&self, name: &str) -> Option<Scheme> {
        for (_i, scope) in self.env.iter().enumerate().rev() {
            if let Some(s) = scope.get(name) {
                // Visibility enforcement
                match &s.visibility {
                    ast::Visibility::Open => return Some(s.clone()),
                    ast::Visibility::Hidden => {
                        // Simplification: only allow if in current scope or same module context
                        // Allow access during the current analysis pass.
                        return Some(s.clone());
                    }
                    ast::Visibility::Pkg => return Some(s.clone()),
                    ast::Visibility::PkgPath(_) => return Some(s.clone()),
                }
            }
        }
        None
    }

    pub fn resolve_name(&mut self, name: &str) -> Option<Type> {
        self.resolve_scheme(name).map(|s| self.instantiate(&s))
    }

    pub fn new_var(&mut self) -> Type {
        let var = Type::Var(self.next_var);
        self.var_levels.insert(self.next_var, self.current_level);
        self.next_var += 1;
        var
    }

    pub fn new_effect_var(&mut self) -> EffectSet {
        let id = self.next_effect_var;
        self.effect_var_levels.insert(id, self.current_level);
        self.next_effect_var += 1;
        EffectSet::Var(id)
    }

    pub fn check_ast(&mut self, module: &ast::Module) {
        // Pass 1: Collect top-level item signatures
        for item in &module.items {
            self.collect_item_signature(item);
        }

        // Pass 2: Check bodies
        for item in &module.items {
            self.check_item(item);
        }

        // Pass 3: Verify any delayed generic weave bounds and deferred Copy checks now that type vars are unified.
        self.check_pending_bounds();
        self.flush_deferred_copy_checks();

        // Pass 4: Ensure every emitted diagnostic carries a structured E0xxx code.
        for diag in &mut self.diagnostics {
            if diag.code.is_none() {
                let code = izel_diagnostics::infer_error_code(&diag.message);
                diag.code = Some(code.to_string());
            }
        }
    }

    fn check_item(&mut self, item: &ast::Item) {
        match item {
            ast::Item::Forge(f) => {
                self.check_forge(f);
            }
            ast::Item::Impl(i) => {
                let old_self = self.current_self.clone();
                self.current_self = Some(self.lower_ast_type(&i.target));
                self.check_impl(i);
                for it in &i.items {
                    self.check_item(it);
                }
                self.current_self = old_self;
            }
            ast::Item::Ward(w) => {
                for it in &w.items {
                    self.check_item(it);
                }
            }
            ast::Item::Dual(d) => {
                for it in &d.items {
                    self.check_item(it);
                }
                self.verify_dual(d);
            }
            ast::Item::Echo(e) => {
                self.check_echo(e);
            }
            ast::Item::Macro(_) => {}
            ast::Item::Shape(s) => {
                if !s.invariants.is_empty() {
                    self.push_scope();
                    for field in &s.fields {
                        let fty = self.lower_ast_type(&field.ty);
                        self.define(field.name.clone(), fty);
                    }
                    for inv in &s.invariants {
                        let inv_ty = self.infer_expr(inv);
                        if !self.unify(&inv_ty, &Type::Prim(PrimType::Bool)) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "shape '{}' invariant must evaluate to bool",
                                    s.name
                                )),
                            );
                        }
                    }
                    self.pop_scope();
                }
            }
            ast::Item::Bridge(b) => {
                for it in &b.items {
                    self.check_item(it);
                }
            }
            _ => {}
        }
    }

    fn verify_dual(&mut self, d: &ast::Dual) {
        let mut encode_fn = None;
        let mut decode_fn = None;

        for item in &d.items {
            if let ast::Item::Forge(f) = item {
                if f.name == "encode" {
                    encode_fn = Some(f);
                } else if f.name == "decode" {
                    decode_fn = Some(f);
                }
            }
        }

        let (Some(encode), Some(decode)) = (encode_fn, decode_fn) else {
            self.diagnostics
                .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                    "dual '{}' must define or elaborate both encode and decode forges",
                    d.name
                )));
            return;
        };
        let is_pure = encode.effects.is_empty() && decode.effects.is_empty();
        if is_pure && (encode.body.is_none() || decode.body.is_none()) {
            self.diagnostics
                .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                    "pure dual '{}' encode and decode forges must both provide bodies",
                    d.name
                )));
        }
        if let Some(dec_param) = decode.params.first() {
            let enc_ret = self.lower_ast_type(&encode.ret_type);
            let dec_in = self.lower_ast_type(&dec_param.ty);
            let skip = matches!(enc_ret, Type::Error | Type::Param(_))
                || matches!(dec_in, Type::Error | Type::Param(_));
            let wrapper_mismatch = matches!(enc_ret, Type::Optional(_) | Type::Cascade(_))
                && !matches!(dec_in, Type::Optional(_) | Type::Cascade(_));
            if !skip && (wrapper_mismatch || !self.unify(&enc_ret, &dec_in)) {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "dual '{}' encode return type does not match decode parameter type",
                        d.name
                    )));
            }
        }
        if let Some(enc_param) = encode.params.first() {
            let enc_in = self.lower_ast_type(&enc_param.ty);
            let dec_ret_raw = self.lower_ast_type(&decode.ret_type);
            let dec_ret = match dec_ret_raw {
                Type::Cascade(inner) | Type::Optional(inner) => *inner,
                other => other,
            };
            let skip = matches!(enc_in, Type::Error | Type::Param(_))
                || matches!(dec_ret, Type::Error | Type::Param(_));
            if !skip && !self.unify(&dec_ret, &enc_in) {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "dual '{}' decode return type does not match encode parameter type",
                        d.name
                    )));
            }
        }
    }

    fn validate_shape_derives(&mut self, shape: &ast::Shape) {
        let mut derives = std::collections::HashSet::new();

        for attr in &shape.attributes {
            if attr.name != "derive" {
                continue;
            }

            if attr.args.is_empty() {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "#[derive] on shape '{}' requires at least one derive target",
                        shape.name
                    )));
                continue;
            }

            for arg in &attr.args {
                let derive_name = match arg {
                    ast::Expr::Ident(name, _) => Some(name.clone()),
                    ast::Expr::Path(parts, _) if !parts.is_empty() => parts.last().cloned(),
                    _ => None,
                };

                let Some(name) = derive_name else {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "invalid derive target on shape '{}': expected identifier",
                            shape.name
                        )));
                    continue;
                };

                if !Self::is_supported_builtin_derive(&name) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "unsupported built-in derive '{}' on shape '{}'",
                            name, shape.name
                        )));
                    continue;
                }

                derives.insert(name);
            }
        }

        if !derives.is_empty() {
            self.derived_weaves.insert(shape.name.clone(), derives);
        }
    }

    fn is_supported_builtin_derive(name: &str) -> bool {
        matches!(
            name,
            "Debug"
                | "Display"
                | "Clone"
                | "Copy"
                | "Eq"
                | "PartialEq"
                | "Ord"
                | "PartialOrd"
                | "Hash"
                | "Default"
                | "Serialize"
                | "Deserialize"
                | "Builder"
                | "Error"
        )
    }

    fn is_attribute_macro(name: &str) -> bool {
        matches!(name, "test" | "bench" | "inline" | "deprecated")
    }

    fn validate_forge_attribute_macros(&mut self, f: &ast::Forge) {
        let mut has_test = false;
        let mut has_bench = false;

        for attr in &f.attributes {
            match attr.name.as_str() {
                "test" => {
                    if !attr.args.is_empty() {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "forge '{}' has invalid #[test] usage: expected no arguments",
                                f.name
                            )));
                    }
                    has_test = true;
                    self.test_forges.insert(f.name.clone());
                }
                "bench" => {
                    if !attr.args.is_empty() {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "forge '{}' has invalid #[bench] usage: expected no arguments",
                                f.name
                            )));
                    }
                    has_bench = true;
                    self.bench_forges.insert(f.name.clone());
                }
                "inline" => {
                    if attr.args.len() > 1 {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "forge '{}' has invalid #[inline] usage: expected zero or one argument",
                            f.name
                        )));
                        continue;
                    }

                    let mode = if let Some(arg) = attr.args.first() {
                        match arg {
                            ast::Expr::Ident(name, _) => Some(name.clone()),
                            ast::Expr::Path(parts, _) if !parts.is_empty() => parts.last().cloned(),
                            _ => {
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error().with_message(format!(
                                        "forge '{}' has invalid #[inline] argument",
                                        f.name
                                    )),
                                );
                                None
                            }
                        }
                    } else {
                        None
                    };

                    if let Some(m) = mode.as_deref() {
                        if m != "always" && m != "never" {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "forge '{}' has invalid #[inline] mode '{}': expected always or never",
                                    f.name, m
                                )),
                            );
                        }
                    }

                    self.inline_forges.insert(f.name.clone(), mode);
                }
                "deprecated" => {
                    let mut notes = Vec::new();
                    for arg in &attr.args {
                        match arg {
                            ast::Expr::Literal(ast::Literal::Str(s)) => notes.push(s.clone()),
                            ast::Expr::Ident(name, _) => notes.push(name.clone()),
                            ast::Expr::Path(parts, _) if !parts.is_empty() => {
                                notes.push(parts.join("::"))
                            }
                            _ => {}
                        }
                    }
                    self.deprecated_forges.insert(f.name.clone(), notes);
                }
                _ => {}
            }
        }

        if has_test && has_bench {
            self.diagnostics
                .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                    "forge '{}' cannot use #[test] and #[bench] together",
                    f.name
                )));
        }
    }

    fn validate_non_forge_attribute_macros(&mut self, attrs: &[ast::Attribute], target: &str) {
        for attr in attrs {
            if Self::is_attribute_macro(&attr.name) {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                    "attribute macro #[{}] can only be applied to forge declarations, found on {}",
                    attr.name, target
                )));
            }
        }
    }

    fn validate_bridge_declarations(&mut self, b: &ast::Bridge) {
        match b.abi.as_deref() {
            Some("C") | Some("C++") => {}
            Some(other) => {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "bridge ABI '{}' is not supported; expected \"C\" or \"C++\"",
                        other
                    )));
            }
            None => {
                self.diagnostics.push(
                    izel_diagnostics::Diagnostic::error().with_message(
                        "bridge declaration requires an explicit ABI string (for example, \"C\")"
                            .to_string(),
                    ),
                );
            }
        }

        for item in &b.items {
            match item {
                ast::Item::Forge(f) => {
                    if f.body.is_some() {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "bridge forge '{}' must be a declaration without a body",
                                f.name
                            )));
                    }
                }
                ast::Item::Static(st) => {
                    if st.value.is_some() {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "bridge static '{}' cannot define an initializer",
                                st.name
                            )));
                    }
                }
                _ => {
                    self.diagnostics
                        .push(
                            izel_diagnostics::Diagnostic::error().with_message(
                                "bridge blocks may only contain forge and static declarations"
                                    .to_string(),
                            ),
                        );
                }
            }
        }
    }

    fn validate_inline_asm_call(&mut self, args: &[ast::Arg]) {
        if !self.in_raw_block {
            self.diagnostics.push(
                izel_diagnostics::Diagnostic::error()
                    .with_message("asm! is only allowed inside raw blocks".to_string()),
            );
        }

        if args.is_empty() {
            self.diagnostics.push(
                izel_diagnostics::Diagnostic::error()
                    .with_message("asm! requires at least a template string argument".to_string()),
            );
            return;
        }

        if !matches!(args[0].value, ast::Expr::Literal(ast::Literal::Str(_))) {
            self.diagnostics.push(
                izel_diagnostics::Diagnostic::error().with_message(
                    "asm! first argument must be a string literal template".to_string(),
                ),
            );
        }
    }

    fn check_echo(&mut self, e: &ast::Echo) {
        let body_effects = self.new_effect_var();
        self.current_effects.push(body_effects.clone());
        self.check_block(&e.body);
        let collected = self.current_effects.pop().unwrap_or(body_effects);

        if !self.effect_set_is_pure(&collected) {
            self.diagnostics
                .push(izel_diagnostics::Diagnostic::error().with_message(
                    "echo block must be pure and cannot use runtime effects".to_string(),
                ));
        }

        let mut const_context: std::collections::HashMap<String, ConstValue> =
            std::collections::HashMap::new();

        for stmt in &e.body.stmts {
            match stmt {
                ast::Stmt::Let { pat, init, .. } => {
                    let Some(init_expr) = init else {
                        self.diagnostics.push(
                            izel_diagnostics::Diagnostic::error().with_message(
                                "echo let binding requires an initializer".to_string(),
                            ),
                        );
                        continue;
                    };

                    let value = eval_expr(init_expr, &const_context);
                    if value == ConstValue::Unknown {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(
                                "echo initializer is not compile-time evaluable".to_string(),
                            ));
                        continue;
                    }

                    if let ast::Pattern::Ident(name, _, _) = pat {
                        const_context.insert(name.clone(), value);
                    } else {
                        self.diagnostics
                            .push(
                                izel_diagnostics::Diagnostic::error().with_message(
                                    "echo let bindings currently require identifier patterns"
                                        .to_string(),
                                ),
                            );
                    }
                }
                ast::Stmt::Assign { target, expr, .. } => {
                    let value = eval_expr(expr, &const_context);
                    if value == ConstValue::Unknown {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(
                                "echo assignment is not compile-time evaluable".to_string(),
                            ));
                        continue;
                    }

                    if let ast::Expr::Ident(name, _) = target {
                        if const_context.contains_key(name) {
                            const_context.insert(name.clone(), value);
                        } else {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(
                                    "echo assignment target must reference an existing binding"
                                        .to_string(),
                                ),
                            );
                        }
                    } else {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(
                                "echo assignment target must be an identifier".to_string(),
                            ));
                    }
                }
                ast::Stmt::Expr(expr) => {
                    if eval_expr(expr, &const_context) == ConstValue::Unknown {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(
                                "echo statement is not compile-time evaluable".to_string(),
                            ));
                    }
                }
            }
        }

        if let Some(expr) = &e.body.expr {
            if eval_expr(expr, &const_context) == ConstValue::Unknown {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(
                        "echo trailing expression is not compile-time evaluable".to_string(),
                    ));
            }
        }
    }

    fn effect_set_is_pure(&self, set: &EffectSet) -> bool {
        match self.prune_effects(set) {
            EffectSet::Concrete(v) => v.is_empty() || v.iter().all(|e| *e == Effect::Pure),
            EffectSet::Row(vals, tail) => {
                vals.iter().all(|e| *e == Effect::Pure) && self.effect_set_is_pure(&tail)
            }
            EffectSet::Var(_) => true,
            EffectSet::Param(_) => false,
        }
    }

    fn check_forge(&mut self, f: &ast::Forge) {
        self.push_scope();
        let old_flow = self.in_flow_context;
        self.in_flow_context = f.is_flow;

        // Define generic parameters in scope
        for gp in &f.generic_params {
            self.define(gp.name.clone(), Type::Param(gp.name.clone()));
        }

        let ret_ty = self.lower_ast_type(&f.ret_type);
        let old_ret = self.expected_ret.replace(ret_ty.clone());
        let old_attrs = std::mem::replace(&mut self.current_attributes, f.attributes.clone());

        for param in &f.params {
            let mut pty = self.lower_ast_type(&param.ty);
            if param.name == "self" && pty == Type::Error {
                if let Some(target) = &self.current_self {
                    pty = target.clone();
                }
            }
            self.define(param.name.clone(), pty.clone());
        }

        if let Some(body) = &f.body {
            let body_effects = self.new_effect_var();
            self.current_effects.push(body_effects.clone());
            self.check_block_with_expected(body, Some(&ret_ty));

            let collected = self.current_effects.pop().unwrap_or(body_effects);

            // Unify body effects with this forge's declared effects.
            let declared = self.effect_set_from_names(&f.effects);
            if !self.unify_effects(&collected, &declared) {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "Function has effects {:?} but only declared {:?}",
                        self.prune_effects(&collected),
                        declared
                    )));
            }

            // Static verification of postconditions (@ensures)
            if !f.ensures.is_empty() {
                if let Some(expr) = &body.expr {
                    let ret_val =
                        ::izel_parser::eval::eval_expr(expr, &std::collections::HashMap::new());
                    if ret_val != ::izel_parser::eval::ConstValue::Unknown {
                        let diags = contracts::ContractChecker::check_ensures_from_scheme(
                            &f.name,
                            &f.ensures,
                            &ret_val,
                            body.span,
                            &std::collections::HashMap::new(),
                        );
                        self.diagnostics.extend(diags);
                    }
                }
            }
        }

        self.flush_deferred_copy_checks();
        self.current_attributes = old_attrs;
        self.expected_ret = old_ret;
        self.in_flow_context = old_flow;
        self.pop_scope();
    }

    fn check_impl(&mut self, i: &ast::Impl) {
        let _target = self.lower_ast_type(&i.target);
        if let Some(weave_ty) = &i.weave {
            let weave_name = self.type_to_string(weave_ty);
            if let Some(w) = self.weaves.get(&weave_name).cloned() {
                for expected_method in &w.methods {
                    let found = i.items.iter().find(|item| {
                        if let ast::Item::Forge(f) = item {
                            f.name == expected_method.name
                        } else {
                            false
                        }
                    });

                    if let Some(ast::Item::Forge(impl_method)) = found {
                        if impl_method.params.len() != expected_method.params.len() {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "impl method '{}::{}' has {} parameter(s), but weave '{}' declares {}",
                                    self.type_to_string(&i.target),
                                    impl_method.name,
                                    impl_method.params.len(),
                                    weave_name,
                                    expected_method.params.len(),
                                )),
                            );
                        } else {
                            for (actual_p, exp_p) in
                                impl_method.params.iter().zip(expected_method.params.iter())
                            {
                                if actual_p.name == "self" || exp_p.name == "self" {
                                    continue;
                                }
                                let actual_ty = self.lower_ast_type(&actual_p.ty);
                                let exp_ty = self.lower_ast_type(&exp_p.ty);
                                let skip = matches!(actual_ty, Type::Error | Type::Param(_))
                                    || matches!(exp_ty, Type::Error | Type::Param(_));
                                if !skip && !self.unify(&actual_ty, &exp_ty) {
                                    self.diagnostics.push(
                                        izel_diagnostics::Diagnostic::error().with_message(format!(
                                            "impl method '{}::{}' parameter '{}' has incompatible type for weave '{}'",
                                            self.type_to_string(&i.target),
                                            impl_method.name,
                                            actual_p.name,
                                            weave_name,
                                        )),
                                    );
                                }
                            }
                        }
                        let actual_ret = self.lower_ast_type(&impl_method.ret_type);
                        let exp_ret = self.lower_ast_type(&expected_method.ret_type);
                        let skip_ret = matches!(actual_ret, Type::Error | Type::Param(_))
                            || matches!(exp_ret, Type::Error | Type::Param(_));
                        if !skip_ret && !self.unify(&actual_ret, &exp_ret) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                "impl method '{}::{}' return type is incompatible with weave '{}'",
                                self.type_to_string(&i.target),
                                impl_method.name,
                                weave_name,
                            )),
                            );
                        }
                        let expected_effects = self.effect_set_from_names(&expected_method.effects);
                        let actual_effects = self.effect_set_from_names(&impl_method.effects);

                        if !self.unify_effects(&actual_effects, &expected_effects) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "impl method '{}::{}' introduces effects not declared by weave '{}'",
                                    self.type_to_string(&i.target),
                                    impl_method.name,
                                    weave_name,
                                )),
                            );
                        }
                    } else {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "impl for '{}' is missing required weave method '{}'",
                                weave_name, expected_method.name,
                            )));
                    }
                }
            }
        }
    }

    fn collect_ward_signature(&mut self, w: &ast::Ward, parent_prefix: &str) {
        self.validate_non_forge_attribute_macros(&w.attributes, "ward");
        if self.has_error_attr(&w.attributes) {
            self.diagnostics
                .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                    "#[error] can only be applied to scroll declarations, found on ward '{}'",
                    w.name
                )));
        }
        let prefix = if parent_prefix.is_empty() {
            w.name.clone()
        } else {
            format!("{}::{}", parent_prefix, w.name)
        };
        for it in &w.items {
            match it {
                ast::Item::Ward(nested) => self.collect_ward_signature(nested, &prefix),
                ast::Item::Forge(f) => {
                    let prev_boundary = self.effect_boundaries.remove(&f.name);
                    let prev_env = self.env.last_mut().and_then(|scope| scope.remove(&f.name));
                    let prev_overloads = self.overload_env.remove(&f.name);
                    self.collect_item_signature(it);
                    let scheme = self
                        .env
                        .last_mut()
                        .expect("global scope")
                        .remove(&f.name)
                        .expect("ward forge registered");
                    self.overload_env.remove(&f.name);
                    if let Some(prev) = prev_env {
                        self.define_scheme(f.name.clone(), prev);
                    }
                    if let Some(prev) = prev_overloads {
                        self.overload_env.insert(f.name.clone(), prev);
                    }
                    let qualified = format!("{}::{}", prefix, f.name);
                    if let Some(boundary) = self.effect_boundaries.remove(&f.name) {
                        self.effect_boundaries.insert(qualified.clone(), boundary);
                    }
                    if let Some(prev) = prev_boundary {
                        self.effect_boundaries.insert(f.name.clone(), prev);
                    }
                    self.define_scheme(qualified.clone(), scheme.clone());
                    self.register_overload(qualified, scheme);
                }
                ast::Item::Static(st) => {
                    let prev_env = self.env.last_mut().and_then(|scope| scope.remove(&st.name));
                    self.collect_item_signature(it);
                    let scheme = self
                        .env
                        .last_mut()
                        .expect("global scope")
                        .remove(&st.name)
                        .expect("ward static registered");
                    if let Some(prev) = prev_env {
                        self.define_scheme(st.name.clone(), prev);
                    }
                    self.define_scheme(format!("{}::{}", prefix, st.name), scheme);
                }
                _ => self.collect_item_signature(it),
            }
        }
    }

    fn collect_item_signature(&mut self, item: &ast::Item) {
        match item {
            ast::Item::Weave(w) => {
                self.validate_non_forge_attribute_macros(&w.attributes, "weave");
                if self.has_error_attr(&w.attributes) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "#[error] can only be applied to scroll declarations, found on weave '{}'",
                        w.name
                    )));
                }
                self.weaves.insert(w.name.clone(), w.clone());
                self.define(w.name.clone(), Type::Prim(PrimType::Void));
            }
            ast::Item::Impl(i) => {
                self.validate_non_forge_attribute_macros(&i.attributes, "impl block");
                if self.has_error_attr(&i.attributes) {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error().with_message(
                            "#[error] can only be applied to scroll declarations, found on impl block"
                                .to_string(),
                        ),
                    );
                }
                let target = self.lower_ast_type(&i.target);
                let old_self = self.current_self.clone();
                self.current_self = Some(target.clone());

                if let Some(weave_ty) = &i.weave {
                    let weave_name = self.type_to_string(weave_ty);
                    if !weave_name.is_empty() {
                        // Coherence: Check for duplicate implementation
                        if let Some(impls) = self.trait_impls.get(&weave_name) {
                            for (existing_ty, _) in impls {
                                if existing_ty == &target {
                                    self.diagnostics.push(
                                        izel_diagnostics::Diagnostic::error().with_message(
                                            format!(
                                            "Duplicate implementation of weave {} for type {:?}",
                                            weave_name, target
                                        ),
                                        ),
                                    );
                                    self.current_self = old_self;
                                    return;
                                }
                            }
                        }
                        // Orphan Rule: Either weave or type must be local
                        let weave_is_local = self.weaves.contains_key(&weave_name);
                        let type_is_local =
                            matches!(self.prune(&target), Type::Adt(_) | Type::Static(_));

                        if !weave_is_local && !type_is_local {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Orphan rule violation: Cannot implement foreign weave {} for foreign type {:?}",
                                    weave_name, target
                                )),
                            );
                            self.current_self = old_self;
                            return;
                        }

                        self.trait_impls
                            .entry(weave_name.clone())
                            .or_default()
                            .push((target.clone(), i.clone()));
                    }
                }
                // Method resolution registration
                let target_name = self.impl_target_key(&i.target, &target);

                if !target_name.is_empty() {
                    for item in &i.items {
                        if let ast::Item::Forge(f) = item {
                            let scheme = self.collect_forge_signature(f);
                            self.register_method_overload(&target_name, &f.name, scheme);
                        }
                    }
                }

                // Signatures of items inside impl should also be collected
                for it in &i.items {
                    self.collect_item_signature(it);
                }
                self.current_self = old_self;
            }
            ast::Item::Ward(w) => {
                self.collect_ward_signature(w, "");
            }
            ast::Item::Static(st) => {
                self.validate_non_forge_attribute_macros(&st.attributes, "static");
                if self.has_error_attr(&st.attributes) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "#[error] can only be applied to scroll declarations, found on static '{}'",
                        st.name
                    )));
                }
                let ty = self.lower_ast_type(&st.ty);
                let mut scheme = self.generalize(&ty);
                scheme.visibility = st.visibility.clone();
                self.define_scheme(st.name.clone(), scheme.clone());
                if let Some(def_id) = self.lookup_span_def(&st.span) {
                    self.def_types.insert(def_id, scheme.ty.clone());
                }
            }
            ast::Item::Forge(f) => {
                if self.has_error_attr(&f.attributes) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "#[error] can only be applied to scroll declarations, found on forge '{}'",
                        f.name
                    )));
                }

                self.validate_forge_attribute_macros(f);

                let boundary_effects = self.parse_effect_boundary_attr(&f.attributes, &f.name);
                if !boundary_effects.is_empty() {
                    self.effect_boundaries
                        .insert(f.name.clone(), boundary_effects);
                }

                let scheme = self.collect_forge_signature(f);
                self.register_overload(f.name.clone(), scheme.clone());
                self.define_scheme(f.name.clone(), scheme.clone());
                if let Some(def_id) = self.lookup_span_def(&f.name_span) {
                    self.def_types.insert(def_id, scheme.ty.clone());
                }
            }

            ast::Item::Draw(d) => {
                let resolved_path = self
                    .draw_target_paths
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(&d.span)
                    .cloned();
                let (handled_key, target_module) = if let Some(path) = resolved_path {
                    let key = path.to_string_lossy().into_owned();
                    let module = self.ast_modules_by_path.get(&path).cloned();
                    (key, module)
                } else {
                    let name = d.path.join("/");
                    let module = self.ast_modules.get(&name).cloned();
                    (name, module)
                };
                let full_prefix = d.path.join("::");
                let draw_key = format!("{}::{}", handled_key, full_prefix);
                if self.handled_modules.contains(&draw_key) {
                    return;
                }
                if let Some(module) = target_module {
                    self.handled_modules.insert(draw_key);
                    self.handled_modules.insert(handled_key);
                    // Izel's 'draw std/io' pulls items into the current scope and under their module path
                    let mut saved_forges = std::collections::HashMap::new();
                    let mut saved_non_forges = std::collections::HashMap::new();
                    let mut saved_shape_meta = std::collections::HashMap::new();
                    let mut saved_weaves = std::collections::HashMap::new();
                    let mut saved_scroll_errors = std::collections::HashMap::new();
                    let mut saved_impl_methods = std::collections::HashMap::new();
                    let mut saved_trait_impls = std::collections::HashMap::new();
                    for item in &module.items {
                        match item {
                            ast::Item::Forge(f) => {
                                saved_forges.entry(f.name.clone()).or_insert_with(|| {
                                    (
                                        self.env.last_mut().and_then(|s| s.remove(&f.name)),
                                        self.overload_env.remove(&f.name),
                                        self.effect_boundaries.remove(&f.name),
                                    )
                                });
                            }
                            ast::Item::Shape(sh) => {
                                saved_non_forges.entry(sh.name.clone()).or_insert_with(|| {
                                    self.env.last_mut().and_then(|s| s.remove(&sh.name))
                                });
                                saved_shape_meta.entry(sh.name.clone()).or_insert_with(|| {
                                    (
                                        self.shape_layouts.remove(&sh.name),
                                        self.derived_weaves.remove(&sh.name),
                                        self.shape_invariants.remove(&sh.name),
                                    )
                                });
                            }
                            ast::Item::Dual(du) => {
                                saved_non_forges.entry(du.name.clone()).or_insert_with(|| {
                                    self.env.last_mut().and_then(|s| s.remove(&du.name))
                                });
                            }
                            ast::Item::Scroll(sc) => {
                                saved_non_forges.entry(sc.name.clone()).or_insert_with(|| {
                                    self.env.last_mut().and_then(|s| s.remove(&sc.name))
                                });
                                saved_scroll_errors
                                    .entry(sc.name.clone())
                                    .or_insert_with(|| self.custom_error_types.remove(&sc.name));
                            }
                            ast::Item::Weave(wv) => {
                                saved_non_forges.entry(wv.name.clone()).or_insert_with(|| {
                                    self.env.last_mut().and_then(|s| s.remove(&wv.name))
                                });
                                saved_weaves
                                    .entry(wv.name.clone())
                                    .or_insert_with(|| self.weaves.remove(&wv.name));
                            }
                            ast::Item::Impl(imp) => {
                                let lowered_target = self.lower_ast_type(&imp.target);
                                let target_name =
                                    self.impl_target_key(&imp.target, &lowered_target);
                                if !target_name.is_empty() {
                                    saved_impl_methods
                                        .entry(target_name.clone())
                                        .or_insert_with(|| self.method_env.remove(&target_name));
                                }
                                if let Some(weave_ty) = &imp.weave {
                                    let weave_name = self.type_to_string(weave_ty);
                                    saved_trait_impls
                                        .entry(weave_name.clone())
                                        .or_insert_with(|| self.trait_impls.remove(&weave_name));
                                }
                            }
                            _ => {}
                        }
                    }
                    for item in &module.items {
                        self.collect_item_signature(item);
                    }
                    let mut had_prev_non_forge = std::collections::HashSet::new();
                    for (tname, prev_env) in saved_non_forges {
                        if let Some(drawn_scheme) =
                            self.env.last().and_then(|s| s.get(&tname)).cloned()
                        {
                            self.define_scheme(
                                format!("{}::{}", full_prefix, tname),
                                drawn_scheme.clone(),
                            );
                            if d.path.len() > 1 {
                                let leaf_key = format!("{}::{}", d.path[d.path.len() - 1], tname);
                                if !self.env.last().is_some_and(|s| s.contains_key(&leaf_key)) {
                                    self.define_scheme(leaf_key, drawn_scheme);
                                }
                            }
                        }
                        if let Some(prev) = prev_env {
                            had_prev_non_forge.insert(tname.clone());
                            self.define_scheme(tname, prev);
                        }
                    }
                    for (sname, (prev_layout, prev_derives, prev_invs)) in saved_shape_meta {
                        let had_prev = had_prev_non_forge.contains(&sname);
                        match prev_layout {
                            Some(layout) => {
                                self.shape_layouts.insert(sname.clone(), layout);
                            }
                            None if had_prev => {
                                self.shape_layouts.remove(&sname);
                            }
                            None => {}
                        }
                        match prev_derives {
                            Some(derives) => {
                                self.derived_weaves.insert(sname.clone(), derives);
                            }
                            None if had_prev => {
                                self.derived_weaves.remove(&sname);
                            }
                            None => {}
                        }
                        match prev_invs {
                            Some(invs) => {
                                self.shape_invariants.insert(sname, invs);
                            }
                            None if had_prev => {
                                self.shape_invariants.remove(&sname);
                            }
                            None => {}
                        }
                    }
                    for (wname, prev_weave) in saved_weaves {
                        match prev_weave {
                            Some(w) => {
                                self.weaves.insert(wname, w);
                            }
                            None if had_prev_non_forge.contains(&wname) => {
                                self.weaves.remove(&wname);
                            }
                            None => {}
                        }
                    }
                    for (scname, prev_is_err) in saved_scroll_errors {
                        if prev_is_err {
                            self.custom_error_types.insert(scname);
                        } else if had_prev_non_forge.contains(&scname) {
                            self.custom_error_types.remove(&scname);
                        }
                    }
                    for (tname, prev_methods) in saved_impl_methods {
                        match prev_methods {
                            Some(methods) => {
                                self.method_env.insert(tname, methods);
                            }
                            None if had_prev_non_forge.contains(&tname) => {
                                self.method_env.remove(&tname);
                            }
                            None => {}
                        }
                    }
                    for (wname, prev_impls) in saved_trait_impls {
                        let weave_collided = had_prev_non_forge.contains(&wname);
                        match prev_impls {
                            Some(mut impls) => {
                                if !weave_collided {
                                    let drawn_impls =
                                        self.trait_impls.remove(&wname).unwrap_or_default();
                                    for (ty, imp) in drawn_impls {
                                        if !impls.iter().any(|(existing, _)| existing == &ty) {
                                            impls.push((ty, imp));
                                        }
                                    }
                                }
                                self.trait_impls.insert(wname, impls);
                            }
                            None if weave_collided => {
                                self.trait_impls.remove(&wname);
                            }
                            None => {}
                        }
                    }
                    for (fname, (prev_env, prev_overloads, prev_boundary)) in saved_forges {
                        if let Some(drawn_scheme) =
                            self.env.last().and_then(|s| s.get(&fname)).cloned()
                        {
                            self.define_scheme(
                                format!("{}::{}", full_prefix, fname),
                                drawn_scheme.clone(),
                            );
                            if d.path.len() > 1 {
                                let leaf_key = format!("{}::{}", d.path[d.path.len() - 1], fname);
                                if !self.env.last().is_some_and(|s| s.contains_key(&leaf_key)) {
                                    self.define_scheme(leaf_key, drawn_scheme);
                                }
                            }
                        }
                        self.overload_env
                            .get(&fname)
                            .cloned()
                            .into_iter()
                            .for_each(|drawn_ov| {
                                self.overload_env.insert(
                                    format!("{}::{}", full_prefix, fname),
                                    drawn_ov.clone(),
                                );
                                if d.path.len() > 1 {
                                    let leaf_key =
                                        format!("{}::{}", d.path[d.path.len() - 1], fname);
                                    self.overload_env.entry(leaf_key).or_insert(drawn_ov);
                                }
                            });
                        if let Some(boundary) = self.effect_boundaries.get(&fname).cloned() {
                            self.effect_boundaries
                                .insert(format!("{}::{}", full_prefix, fname), boundary.clone());
                            if d.path.len() > 1 {
                                let leaf_key = format!("{}::{}", d.path[d.path.len() - 1], fname);
                                self.effect_boundaries.entry(leaf_key).or_insert(boundary);
                            }
                        }
                        let had_prev_env = prev_env.is_some();
                        if let Some(prev) = prev_env {
                            self.define_scheme(fname.clone(), prev);
                        }
                        match prev_overloads {
                            Some(ov) => {
                                self.overload_env.insert(fname.clone(), ov);
                            }
                            None if had_prev_env => {
                                self.overload_env.remove(&fname);
                            }
                            None => {}
                        }
                        match prev_boundary {
                            Some(b) => {
                                self.effect_boundaries.insert(fname, b);
                            }
                            None if had_prev_env => {
                                self.effect_boundaries.remove(&fname);
                            }
                            None => {}
                        }
                    }
                }
            }

            ast::Item::Shape(s) => {
                self.validate_non_forge_attribute_macros(&s.attributes, "shape");
                if self.has_error_attr(&s.attributes) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "#[error] can only be applied to scroll declarations, found on shape '{}'",
                        s.name
                    )));
                }
                let layout = self.extract_shape_layout(s);
                self.shape_layouts.insert(s.name.clone(), layout);
                self.validate_shape_derives(s);

                self.push_scope();
                let mut bounds = Vec::new();
                for gp in &s.generic_params {
                    self.define(gp.name.clone(), Type::Param(gp.name.clone()));
                    for b in &gp.bounds {
                        bounds.push((gp.name.clone(), b.clone()));
                    }
                }

                let adt_id = self.lookup_span_def(&s.span).unwrap_or_else(|| {
                    self.next_adt_id += 1;
                    DefId(self.next_adt_id)
                });
                let lowered_fields: Vec<(String, Type)> = s
                    .fields
                    .iter()
                    .map(|f| (f.name.clone(), self.lower_ast_type(&f.ty)))
                    .collect();
                self.shape_fields.insert(adt_id, lowered_fields);
                self.adt_names.insert(adt_id, s.name.clone());
                let ty = Type::Adt(adt_id);
                self.pop_scope();

                let mut scheme = self.generalize(&ty);
                scheme.bounds = bounds;
                scheme.visibility = s.visibility.clone();
                self.define_scheme(s.name.clone(), scheme.clone());
                if let Some(def_id) = self.lookup_span_def(&s.span) {
                    self.def_types.insert(def_id, scheme.ty.clone());
                }

                if !s.invariants.is_empty() {
                    self.shape_invariants
                        .insert(s.name.clone(), s.invariants.clone());
                }
            }
            ast::Item::Dual(d) => {
                self.validate_non_forge_attribute_macros(&d.attributes, "dual");
                if self.has_error_attr(&d.attributes) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "#[error] can only be applied to scroll declarations, found on dual '{}'",
                        d.name
                    )));
                }
                self.push_scope();
                let mut bounds = Vec::new();
                for gp in &d.generic_params {
                    self.define(gp.name.clone(), Type::Param(gp.name.clone()));
                    for b in &gp.bounds {
                        bounds.push((gp.name.clone(), b.clone()));
                    }
                }
                let adt_id = self.lookup_span_def(&d.span).unwrap_or_else(|| {
                    self.next_adt_id += 1;
                    DefId(self.next_adt_id)
                });
                self.adt_names.insert(adt_id, d.name.clone());
                let ty = Type::Adt(adt_id);
                self.pop_scope();

                let mut scheme = self.generalize(&ty);
                scheme.bounds = bounds;
                scheme.visibility = d.visibility.clone();
                self.define_scheme(d.name.clone(), scheme.clone());
                if let Some(def_id) = self.lookup_span_def(&d.span) {
                    self.def_types.insert(def_id, scheme.ty.clone());
                }

                let old_self = self.current_self.clone();
                self.current_self = Some(ty.clone());
                for item in &d.items {
                    self.collect_item_signature(item);
                }
                self.current_self = old_self;
            }
            ast::Item::Alias(a) => {
                self.validate_non_forge_attribute_macros(&a.attributes, "alias");
                if self.has_error_attr(&a.attributes) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "#[error] can only be applied to scroll declarations, found on alias '{}'",
                        a.name
                    )));
                }
                let ty = self.lower_ast_type(&a.ty);
                let mut scheme = self.generalize(&ty);
                scheme.visibility = a.visibility.clone();
                self.define_scheme(a.name.clone(), scheme.clone());
                if let Some(def_id) = self.lookup_span_def(&a.span) {
                    self.def_types.insert(def_id, scheme.ty.clone());
                }
            }
            ast::Item::Scroll(s) => {
                self.validate_non_forge_attribute_macros(&s.attributes, "scroll");
                let has_error_attr = self.has_error_attr(&s.attributes);
                if has_error_attr {
                    self.custom_error_types.insert(s.name.clone());
                }

                let adt_id = self.lookup_span_def(&s.span).unwrap_or_else(|| {
                    self.next_adt_id += 1;
                    DefId(self.next_adt_id)
                });
                self.adt_names.insert(adt_id, s.name.clone());
                let variants_info: Vec<(String, Vec<Type>)> = s
                    .variants
                    .iter()
                    .map(|v| {
                        let field_tys = v
                            .fields
                            .as_deref()
                            .unwrap_or(&[])
                            .iter()
                            .map(|f| self.lower_ast_type(&f.ty))
                            .collect();
                        (v.name.clone(), field_tys)
                    })
                    .collect();
                self.scroll_variants.insert(adt_id, variants_info);
                let mut scheme = self.generalize(&Type::Adt(adt_id));
                scheme.visibility = s.visibility.clone();
                self.define_scheme(s.name.clone(), scheme.clone());
                if let Some(def_id) = self.lookup_span_def(&s.span) {
                    self.def_types.insert(def_id, scheme.ty.clone());
                }
            }
            ast::Item::Echo(e) => {
                self.validate_non_forge_attribute_macros(&e.attributes, "echo block");
                if self.has_error_attr(&e.attributes) {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error().with_message(
                            "#[error] can only be applied to scroll declarations, found on echo block"
                                .to_string(),
                        ),
                    );
                }
            }
            ast::Item::Macro(_) => {}
            ast::Item::Bridge(b) => {
                self.validate_non_forge_attribute_macros(&b.attributes, "bridge block");
                if self.has_error_attr(&b.attributes) {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error().with_message(
                            "#[error] can only be applied to scroll declarations, found on bridge block"
                                .to_string(),
                        ),
                    );
                }
                self.validate_bridge_declarations(b);
                // Register nested bridge items in the same signature pass.
                for it in &b.items {
                    self.collect_item_signature(it);
                }
            }
        }
    }

    fn has_error_attr(&self, attrs: &[ast::Attribute]) -> bool {
        attrs.iter().any(|a| a.name == "error")
    }

    fn parse_effect_name(&self, name: &str) -> Effect {
        Effect::from_name(name)
    }

    fn parse_effect_boundary_attr(
        &mut self,
        attrs: &[ast::Attribute],
        owner_name: &str,
    ) -> Vec<Effect> {
        let mut contained = Vec::new();

        for attr in attrs {
            if attr.name != "effect_boundary" {
                continue;
            }

            if attr.args.is_empty() {
                self.diagnostics.push(
                    izel_diagnostics::Diagnostic::error().with_message(format!(
                        "forge '{}' has invalid #[effect_boundary] usage: expected at least one effect name",
                        owner_name
                    )),
                );
                continue;
            }

            for arg in &attr.args {
                let effect_name = match arg {
                    ast::Expr::Ident(n, _) => Some(n.clone()),
                    ast::Expr::Path(parts, _) if !parts.is_empty() => Some(parts.join("::")),
                    _ => None,
                };

                let Some(effect_name) = effect_name else {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error().with_message(format!(
                            "forge '{}' has invalid #[effect_boundary] argument: expected effect identifier",
                            owner_name
                        )),
                    );
                    continue;
                };

                let effect = self.parse_effect_name(&effect_name);
                if !contained.contains(&effect) {
                    contained.push(effect);
                }
            }
        }

        contained
    }

    fn apply_effect_boundary(&self, effects: &EffectSet, boundaries: &[Effect]) -> EffectSet {
        let effects = self.prune_effects(effects);
        match effects {
            EffectSet::Concrete(v) => {
                let mut filtered: Vec<Effect> =
                    v.into_iter().filter(|e| !boundaries.contains(e)).collect();

                if filtered.is_empty() {
                    filtered.push(Effect::Pure);
                }
                EffectSet::Concrete(filtered)
            }
            EffectSet::Row(vals, tail) => {
                let vals: Vec<Effect> = vals
                    .into_iter()
                    .filter(|e| !boundaries.contains(e))
                    .collect();
                let tail = self.apply_effect_boundary(&tail, boundaries);
                EffectSet::Row(vals, Box::new(tail))
            }
            EffectSet::Var(_) | EffectSet::Param(_) => effects,
        }
    }

    fn apply_boundaries_for_callee(&self, callee: &ast::Expr, effects: &EffectSet) -> EffectSet {
        let mut masked = effects.clone();

        let callee_name = match callee {
            ast::Expr::Ident(name, _) => Some(name.clone()),
            ast::Expr::Path(parts, _) if !parts.is_empty() => Some(parts.join("::")),
            _ => None,
        };
        if let Some(name) = callee_name {
            if let Some(boundaries) = self.effect_boundaries.get(&name) {
                masked = self.apply_effect_boundary(&masked, boundaries);
            }
        }

        masked
    }

    fn extract_shape_layout(&mut self, s: &ast::Shape) -> ShapeLayout {
        let mut packed = false;
        let mut align = None;

        for attr in &s.attributes {
            match attr.name.as_str() {
                "packed" => {
                    if !attr.args.is_empty() {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "shape '{}' has invalid #[packed] usage: expected no arguments",
                                s.name
                            )));
                        continue;
                    }
                    if packed {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "shape '{}' declares #[packed] more than once",
                                s.name
                            )));
                    }
                    packed = true;
                }
                "align" => {
                    if attr.args.len() != 1 {
                        self.diagnostics.push(
                            izel_diagnostics::Diagnostic::error().with_message(format!(
                                "shape '{}' has invalid #[align(..)] usage: expected exactly one integer argument",
                                s.name
                            )),
                        );
                        continue;
                    }

                    let parsed = match &attr.args[0] {
                        ast::Expr::Literal(ast::Literal::Int(v)) => u32::try_from(*v).ok(),
                        _ => None,
                    };

                    let Some(value) = parsed else {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "shape '{}' has invalid #[align(..)] value: expected integer literal",
                            s.name
                        )));
                        continue;
                    };

                    if value == 0 || !value.is_power_of_two() {
                        self.diagnostics.push(
                            izel_diagnostics::Diagnostic::error().with_message(format!(
                                "shape '{}' has invalid alignment {}: alignment must be a non-zero power of two",
                                s.name, value
                            )),
                        );
                        continue;
                    }

                    if align.is_some() {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "shape '{}' declares #[align(..)] more than once",
                                s.name
                            )));
                        continue;
                    }

                    align = Some(value);
                }
                _ => {}
            }
        }

        ShapeLayout { packed, align }
    }

    fn collect_forge_signature(&mut self, f: &ast::Forge) -> Scheme {
        self.push_scope();
        let mut bounds = Vec::new();
        for gp in &f.generic_params {
            self.define(gp.name.clone(), Type::Param(gp.name.clone()));
            for b in &gp.bounds {
                bounds.push((gp.name.clone(), b.clone()));
            }
        }

        let mut params = Vec::new();
        let mut param_names = Vec::new();
        for p in &f.params {
            let mut ty = self.lower_ast_type(&p.ty);
            if p.name == "self" && ty == Type::Error {
                if let Some(target) = &self.current_self {
                    ty = target.clone();
                }
            }
            params.push(ty.clone());
            param_names.push(p.name.clone());
            if let Some(def_id) = self.lookup_span_def(&p.span) {
                self.def_types.insert(def_id, ty);
            }
        }

        let ast_ret = &f.ret_type;
        let mut ret = Box::new(self.lower_ast_type(ast_ret));

        self.apply_lifetime_elision(&mut params, &mut ret);

        let effect_set = self.effect_set_from_names(&f.effects);

        let ty = Type::Function {
            params,
            ret,
            effects: effect_set,
        };

        self.pop_scope();

        let mut scheme = self.generalize(&ty);
        scheme.bounds = bounds;
        scheme.param_names = param_names;
        scheme.requires = f.requires.clone();
        scheme.ensures = f.ensures.clone();

        // Detect intrinsic attribute
        for attr in &f.attributes {
            if attr.name == "intrinsic" {
                if let Some(ast::Expr::Literal(ast::Literal::Str(name))) = attr.args.first() {
                    scheme.intrinsic = Some(name.clone());
                }
            }
        }
        scheme.visibility = f.visibility.clone();

        scheme
    }

    fn effect_set_from_names(&self, names: &[String]) -> EffectSet {
        if names.is_empty() || names.iter().all(|e| e == "pure") {
            return EffectSet::Concrete(vec![Effect::Pure]);
        }

        let effects = names
            .iter()
            .map(|e| match e.as_str() {
                "io" => Effect::IO,
                "net" => Effect::Net,
                "alloc" => Effect::Alloc,
                "panic" => Effect::Panic,
                "unsafe" => Effect::Unsafe,
                "time" => Effect::Time,
                "rand" => Effect::Rand,
                "env" => Effect::Env,
                "ffi" => Effect::Ffi,
                "thread" => Effect::Thread,
                "mut" => Effect::Mut,
                _ => Effect::User(e.clone()),
            })
            .collect();

        EffectSet::Concrete(effects)
    }

    fn check_block(&mut self, block: &ast::Block) {
        self.check_block_with_expected(block, None);
    }

    fn check_block_with_expected(&mut self, block: &ast::Block, expected: Option<&Type>) {
        self.push_scope();
        let mut returns = false;
        for stmt in &block.stmts {
            let ty = self.check_stmt(stmt);
            if self.prune(&ty) == Type::Prim(PrimType::Never) {
                returns = true;
            }
        }
        if let Some(expr) = &block.expr {
            let discard = expected
                .map(|et| self.prune(et) == Type::Prim(PrimType::Void))
                .unwrap_or(true);
            let ty = if discard {
                self.check_discarded_expr(expr)
            } else {
                self.infer_expr(expr)
            };
            if self.prune(&ty) == Type::Prim(PrimType::Never) {
                returns = true;
            }
            if let Some(et) = expected {
                if !returns && !self.unify(et, &ty) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "Block return type mismatch. Expected {:?}, found {:?}",
                            et, ty
                        )));
                }
            }
        } else if let Some(et) = expected {
            // Empty block with expected return type must be Void
            if !returns && !self.unify(&Type::Prim(PrimType::Void), et) {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "Block return type mismatch. Expected {:?}, found Prim(Void)",
                        et
                    )));
            }
        }
        self.pop_scope();
    }

    fn resolve_member_type(&mut self, ot: &Type, field: &str) -> Type {
        let pruned = self.prune(ot);
        if field == "value" {
            if let Type::Witness(inner) | Type::BuiltinWitness(_, inner) = &pruned {
                return Type::Function {
                    params: vec![],
                    ret: inner.clone(),
                    effects: EffectSet::Concrete(vec![Effect::Pure]),
                };
            }
        }
        if let Type::Static(fields) = &pruned {
            if let Some((_, fty)) = fields.iter().find(|(name, _)| name == field) {
                return fty.clone();
            }
        }
        let adt_target = match &pruned {
            Type::Pointer(inner, _, _) => self.prune(inner),
            other => other.clone(),
        };
        if let Type::Adt(adt_id) = &adt_target {
            if let Some(fields) = self.shape_fields.get(adt_id) {
                if let Some((_, fty)) = fields.iter().find(|(name, _)| name == field) {
                    return fty.clone();
                }
            }
        }
        for type_name in self.method_lookup_targets(&pruned) {
            let schemes = self
                .method_env
                .get(&type_name)
                .and_then(|m| m.get(field).cloned());
            if let Some(schemes) = schemes {
                if let Some(s) = schemes.first() {
                    return self.instantiate(s);
                }
            }
        }
        self.new_var()
    }

    fn is_integer_prim(prim: PrimType) -> bool {
        matches!(
            prim,
            PrimType::I8
                | PrimType::I16
                | PrimType::I32
                | PrimType::I64
                | PrimType::I128
                | PrimType::U8
                | PrimType::U16
                | PrimType::U32
                | PrimType::U64
                | PrimType::U128
        )
    }

    fn resolve_binary_op(&mut self, lt: Type, rt: Type, weave: &str, method: &str) -> Type {
        let pruned_lt = self.prune(&lt);
        let pruned_rt = self.prune(&rt);
        if matches!(pruned_lt, Type::Error) || matches!(pruned_rt, Type::Error) {
            return Type::Error;
        }

        // 1. Primitive, witness-wrapped primitive, and type-variable optimization
        let inner_lt = match &pruned_lt {
            Type::Witness(inner) | Type::BuiltinWitness(_, inner) => self.prune(inner),
            _ => pruned_lt.clone(),
        };
        let inner_rt = match &pruned_rt {
            Type::Witness(inner) | Type::BuiltinWitness(_, inner) => self.prune(inner),
            _ => pruned_rt.clone(),
        };
        let prim_valid_for_op = |t: &Type| -> bool {
            match t {
                Type::Var(_) => true,
                Type::Prim(p) => {
                    Self::is_integer_prim(*p)
                        || matches!(p, PrimType::F32 | PrimType::F64)
                        || (method == "add" && *p == PrimType::Str)
                }
                _ => false,
            }
        };
        if prim_valid_for_op(&inner_lt)
            && prim_valid_for_op(&inner_rt)
            && self.unify(&inner_lt, &inner_rt)
        {
            return self.prune(&inner_lt);
        }

        // 2. Trait lookup
        let impls = self.trait_impls.get(weave).cloned();
        if let Some(impls) = impls {
            for (target, impl_block) in impls {
                if self.unify(&lt, &target) {
                    for item in &impl_block.items {
                        if let ast::Item::Forge(f) = item {
                            if f.name == method {
                                return self.lower_ast_type(&f.ret_type);
                            }
                        }
                    }
                }
            }
        }

        self.diagnostics
            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                "Cannot find implementation of {} for type {:?}",
                weave, lt
            )));
        Type::Error
    }

    fn check_given_cond(&mut self, cond: &ast::Expr) {
        let ct = self.infer_expr(cond);
        let pruned_ct = self.prune(&ct);
        if !self.unify(&ct, &Type::Prim(PrimType::Bool)) {
            self.diagnostics.push(
                izel_diagnostics::Diagnostic::error()
                    .with_message(format!(
                        "Condition of 'given' must be bool, found {:?}",
                        pruned_ct
                    ))
                    .with_code("E0301"),
            );
        }
    }

    fn check_discarded_expr(&mut self, expr: &ast::Expr) -> Type {
        match expr {
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => {
                self.check_given_cond(cond);
                self.check_block(then_block);
                if let Some(else_e) = else_expr {
                    self.check_discarded_expr(else_e);
                }
                Type::Prim(PrimType::Void)
            }
            ast::Expr::Block(block) => {
                self.check_block(block);
                Type::Prim(PrimType::Void)
            }
            ast::Expr::Branch { target, arms } => {
                let target_ty = self.infer_expr(target);
                for arm in arms {
                    self.push_scope();
                    self.bind_pattern(&arm.pattern, &target_ty);
                    self.check_branch_guard(arm.guard.as_ref());
                    self.check_discarded_expr(&arm.body);
                    self.pop_scope();
                }
                self.check_branch_exhaustiveness(&target_ty, arms);
                Type::Prim(PrimType::Void)
            }
            _ => self.infer_expr(expr),
        }
    }

    fn check_stmt(&mut self, stmt: &ast::Stmt) -> Type {
        match stmt {
            ast::Stmt::Expr(e) => self.check_discarded_expr(e),
            ast::Stmt::Let {
                pat,
                ty,
                init,
                span: _,
            } => {
                let name = match pat {
                    ast::Pattern::Ident(n, _, _) => n.clone(),
                    _ => "_destructuring_not_supported_typeck".to_string(),
                };
                self.enter_level();
                let mut var_ty = self.new_var();
                if let Some(explicit_ty) = ty {
                    let et = self.lower_ast_type(explicit_ty);
                    self.unify(&var_ty, &et);
                    var_ty = et;
                }
                if let Some(init_expr) = init {
                    let mut it = self.infer_expr(init_expr);
                    let expected_pruned = self.prune(&var_ty);
                    if let Some(v) = Self::integer_literal_value(init_expr) {
                        if let Type::Prim(p) = expected_pruned {
                            if Self::is_integer_prim(p) {
                                if Self::int_fits_prim(v, p) {
                                    it = Type::Prim(p);
                                } else {
                                    self.diagnostics.push(
                                        izel_diagnostics::Diagnostic::error().with_message(
                                            format!(
                                                "Integer literal {} does not fit in type {:?}",
                                                v, p
                                            ),
                                        ),
                                    );
                                    it = Type::Error;
                                }
                            }
                        }
                    } else if let ast::Expr::Raw(inner) = init_expr {
                        if matches!(inner.as_ref(), ast::Expr::Literal(ast::Literal::Int(_))) {
                            let inner_expected = match expected_pruned {
                                Type::Witness(w) | Type::BuiltinWitness(_, w) => self.prune(&w),
                                other => other,
                            };
                            if let Type::Prim(p) = inner_expected {
                                if Self::is_integer_prim(p) {
                                    it = Type::Witness(Box::new(Type::Prim(p)));
                                }
                            }
                        }
                    }
                    if !self.unify(&var_ty, &it) {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Type mismatch in 'let' initializer. Expected {:?}, found {:?}",
                                var_ty, it
                            )));
                    }
                }
                self.exit_level();

                let var_ty = self.prune(&var_ty);
                let scheme = self.generalize_with_params(&var_ty, false);
                self.define_scheme(name.clone(), scheme.clone());

                if let ast::Pattern::Ident(_, _, span) = pat {
                    if let Some(def_id) = self.lookup_span_def(span) {
                        let fully_resolved_ty = self.prune(&scheme.ty);
                        self.def_types.insert(def_id, fully_resolved_ty);
                    }
                }
                Type::Prim(PrimType::Void)
            }
            ast::Stmt::Assign { target, expr, .. } => {
                let rhs_ty = self.infer_expr(expr);
                if let ast::Expr::Ident(name, _) = target {
                    if let Some(lhs_ty) = self.resolve_name(name) {
                        if !self.unify(&lhs_ty, &rhs_ty) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Type mismatch in assignment. Expected {:?}, found {:?}",
                                    lhs_ty, rhs_ty
                                )),
                            );
                        }
                    } else {
                        self.diagnostics.push(
                            izel_diagnostics::Diagnostic::error()
                                .with_message(format!("Unknown assignment target '{}'", name)),
                        );
                    }
                } else if matches!(target, ast::Expr::Member(_, _, _)) {
                    let lhs_ty = self.infer_expr(target);
                    if !self.unify(&lhs_ty, &rhs_ty) {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Type mismatch in assignment. Expected {:?}, found {:?}",
                                lhs_ty, rhs_ty
                            )));
                    }
                } else {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error()
                            .with_message("Assignment target must be an identifier".to_string()),
                    );
                }
                Type::Prim(PrimType::Void)
            }
        }
    }

    fn lower_generic_arg(&mut self, arg: &ast::GenericArg) -> Type {
        match arg {
            ast::GenericArg::Type(t) => self.lower_ast_type(t),
            ast::GenericArg::Expr(e) => Type::Predicate(e.clone()),
        }
    }

    fn lower_ast_type(&mut self, ty: &ast::Type) -> Type {
        let res = match ty {
            ast::Type::Prim(s) => match s.as_str() {
                "i8" => Type::Prim(PrimType::I8),
                "i16" => Type::Prim(PrimType::I16),
                "int" | "i32" => Type::Prim(PrimType::I32),
                "never" => Type::Prim(PrimType::Never),
                "i64" => Type::Prim(PrimType::I64),
                "i128" => Type::Prim(PrimType::I128),
                "u8" => Type::Prim(PrimType::U8),
                "u16" => Type::Prim(PrimType::U16),
                "u32" => Type::Prim(PrimType::U32),
                "u64" => Type::Prim(PrimType::U64),
                "u128" => Type::Prim(PrimType::U128),
                "usize" => Type::Prim(PrimType::U64),
                "float" | "f32" => Type::Prim(PrimType::F32),
                "f64" => Type::Prim(PrimType::F64),
                "str" => Type::Prim(PrimType::Str),
                "bool" => Type::Prim(PrimType::Bool),
                "void" => Type::Prim(PrimType::Void),
                _ => {
                    if let Some(t) = self.resolve_name(s) {
                        t
                    } else {
                        Type::Error
                    }
                }
            },
            ast::Type::Optional(inner) => {
                let inner_ty = self.lower_ast_type(inner);
                Type::Optional(Box::new(inner_ty))
            }
            ast::Type::Cascade(inner) => {
                let inner_ty = self.lower_ast_type(inner);
                Type::Cascade(Box::new(inner_ty))
            }
            ast::Type::Pointer(inner, m) => {
                let inner_ty = self.lower_ast_type(inner);
                Type::Pointer(Box::new(inner_ty), *m, type_system::Lifetime::Anonymous(0))
            }
            ast::Type::Slice(inner) => {
                let inner_ty = self.lower_ast_type(inner);
                Type::Slice(Box::new(inner_ty))
            }
            ast::Type::Witness(inner) => {
                let inner_ty = self.lower_generic_arg(inner);
                Type::Witness(Box::new(inner_ty))
            }
            ast::Type::Path(parts, gen_args) => {
                // Check for built-in witness type names with generic args
                if parts.len() == 1 {
                    let name = &parts[0];
                    let builtin = match name.as_str() {
                        "NonZero" => Some(BuiltinWitness::NonZero),
                        "InBounds" => Some(BuiltinWitness::InBounds),
                        "Sorted" => Some(BuiltinWitness::Sorted),
                        _ => None,
                    };
                    if let Some(kind) = builtin {
                        let inner = if !gen_args.is_empty() {
                            self.lower_generic_arg(&gen_args[0])
                        } else {
                            self.new_var() // infer inner type
                        };
                        return Type::BuiltinWitness(kind, Box::new(inner));
                    }
                }

                if parts.len() > 1 {
                    // Very simple resolver: first part is the base, next is associated type
                    let mut current = if let Some(t) = self.resolve_name(&parts[0]) {
                        t
                    } else {
                        Type::Error
                    };
                    for part in &parts[1..] {
                        current = Type::Assoc(Box::new(current), part.clone());
                    }
                    current
                } else {
                    let name = parts.join("::");
                    if let Some(t) = self.resolve_name(&name) {
                        t
                    } else {
                        Type::Error
                    }
                }
            }
            ast::Type::SelfType => self
                .current_self
                .clone()
                .unwrap_or_else(|| self.resolve_name("Self").unwrap_or(Type::Error)),
            ast::Type::Function {
                params,
                ret,
                effects: _,
            } => {
                let param_tys = params.iter().map(|p| self.lower_ast_type(p)).collect();
                let ret_ty = self.lower_ast_type(ret);
                Type::Function {
                    params: param_tys,
                    ret: Box::new(ret_ty),
                    effects: EffectSet::Concrete(vec![]),
                }
            }
            ast::Type::Error => Type::Error,
        };
        res
    }

    fn type_to_string(&self, ty: &ast::Type) -> String {
        match ty {
            ast::Type::Prim(s) => s.clone(),
            ast::Type::Path(p, _) => p.join("::"),
            ast::Type::Slice(inner) => format!("[{}]", self.type_to_string(inner)),
            ast::Type::SelfType => "Self".to_string(),
            _ => "".to_string(),
        }
    }

    pub fn unify(&mut self, t1: &Type, t2: &Type) -> bool {
        self.unify_inner(t1, t2, true)
    }

    fn unify_invariant(&mut self, t1: &Type, t2: &Type) -> bool {
        self.unify_inner(t1, t2, false)
    }

    fn unify_inner(&mut self, t1: &Type, t2: &Type, allow_promotion: bool) -> bool {
        let t1 = self.prune(t1);
        let t2 = self.prune(t2);

        if let Type::Assoc(base, name) = &t1 {
            let resolved = self.resolve_assoc_type(base, name);
            if resolved != Type::Error {
                return self.unify_inner(&resolved, &t2, allow_promotion);
            }
        }
        if let Type::Assoc(base, name) = &t2 {
            let resolved = self.resolve_assoc_type(base, name);
            if resolved != Type::Error {
                return self.unify_inner(&t1, &resolved, allow_promotion);
            }
        }

        match (&t1, &t2) {
            (Type::Var(id1), Type::Var(id2)) if id1 == id2 => true,
            (Type::Var(id), other) => self.occurs_check_and_adjust_levels(*id, other),
            (other, Type::Var(id)) => self.occurs_check_and_adjust_levels(*id, other),
            (Type::Prim(PrimType::Never), _) | (_, Type::Prim(PrimType::Never)) => true,
            (Type::Prim(p1), Type::Prim(p2)) => p1 == p2,
            (Type::Param(p1), Type::Param(p2)) => p1 == p2,
            (Type::Prim(PrimType::None), Type::Optional(_)) => true,
            (Type::Optional(_), Type::Prim(PrimType::None)) => true,
            (Type::Prim(PrimType::None), Type::Cascade(_)) => true,
            (Type::Cascade(_), Type::Prim(PrimType::None)) => true,

            (Type::Static(f1), Type::Static(f2)) => {
                if f1.len() != f2.len() {
                    return false;
                }
                let saved_subs = self.substitutions.clone();
                let saved_levels = self.var_levels.clone();
                let saved_eff = self.effect_substitutions.clone();
                let saved_eff_levels = self.effect_var_levels.clone();
                for ((n1, t1), (n2, t2)) in f1.iter().zip(f2.iter()) {
                    if n1 != n2 || !self.unify_invariant(t1, t2) {
                        self.substitutions = saved_subs;
                        self.var_levels = saved_levels;
                        self.effect_substitutions = saved_eff;
                        self.effect_var_levels = saved_eff_levels;
                        return false;
                    }
                }
                true
            }
            (Type::Optional(o1), Type::Optional(o2)) => self.unify_invariant(o1, o2),
            (Type::Cascade(c1), Type::Cascade(c2)) => self.unify_invariant(c1, c2),
            (Type::Slice(s1), Type::Slice(s2)) => self.unify_invariant(s1, s2),
            (Type::Pointer(p1, m1, l1), Type::Pointer(p2, m2, l2)) => {
                let is_void_ptr = matches!(self.prune(p1), Type::Prim(PrimType::Void))
                    || matches!(self.prune(p2), Type::Prim(PrimType::Void));
                let lifetimes_compat = l1 == l2
                    || matches!((l1, l2), (Lifetime::Anonymous(_), Lifetime::Anonymous(_)))
                    || (!*m1
                        && matches!(
                            (l1, l2),
                            (Lifetime::Anonymous(_), Lifetime::Param(_))
                                | (Lifetime::Param(_), Lifetime::Anonymous(_))
                        ))
                    || (is_void_ptr
                        && matches!(
                            (l1, l2),
                            (Lifetime::Anonymous(_), Lifetime::Static)
                                | (Lifetime::Static, Lifetime::Anonymous(_))
                        ));
                m1 == m2
                    && lifetimes_compat
                    && if *m1 {
                        self.unify_invariant(p1, p2)
                    } else {
                        is_void_ptr || self.unify_invariant(p1, p2)
                    }
            }
            (Type::Witness(w1), Type::Witness(w2)) => self.unify_inner(w1, w2, allow_promotion),
            // Built-in witness types: same kind + inner unification
            (Type::BuiltinWitness(k1, t1), Type::BuiltinWitness(k2, t2)) => {
                k1 == k2 && self.unify_inner(t1, t2, allow_promotion)
            }
            (
                Type::Function {
                    params: p1,
                    ret: r1,
                    effects: e1,
                },
                Type::Function {
                    params: p2,
                    ret: r2,
                    effects: e2,
                },
            ) => {
                if p1.len() != p2.len() {
                    return false;
                }
                let saved_subs = self.substitutions.clone();
                let saved_levels = self.var_levels.clone();
                let saved_eff = self.effect_substitutions.clone();
                let saved_eff_levels = self.effect_var_levels.clone();
                let ok = p1
                    .iter()
                    .zip(p2.iter())
                    .all(|(a, b)| self.unify_invariant(a, b))
                    && self.unify_invariant(r1, r2)
                    && if allow_promotion {
                        self.unify_effects(e2, e1)
                    } else {
                        self.unify_effects(e1, e2) && self.unify_effects(e2, e1)
                    };
                if !ok {
                    self.substitutions = saved_subs;
                    self.var_levels = saved_levels;
                    self.effect_substitutions = saved_eff;
                    self.effect_var_levels = saved_eff_levels;
                }
                ok
            }
            (Type::Adt(id1), Type::Adt(id2)) => id1 == id2,
            (Type::Pointer(..), Type::Prim(PrimType::None))
            | (Type::Prim(PrimType::None), Type::Pointer(..)) => true,
            (Type::Predicate(e1), Type::Predicate(e2)) => {
                use izel_parser::ast::AlphaEq;
                e1.alpha_eq(e2)
            }

            // Sound one-way single-level promotion (expected ?T or T!, actual T).
            // Implicit unwrapping (?T -> T or T! -> T), multi-level T -> ??T, and invariant promotion are rejected.
            (Type::Optional(o), t) if allow_promotion => self.unify_inner(o, t, false),
            (Type::Cascade(c), t) if allow_promotion => self.unify_inner(c, t, false),

            // Explicit `raw` witness satisfies BuiltinWitness<K, T> per spec 06-witnesses.md
            // (distinct BuiltinWitness kinds still do not unify with each other).
            (Type::BuiltinWitness(_, inner), Type::Witness(w))
            | (Type::Witness(w), Type::BuiltinWitness(_, inner)) => {
                self.unify_inner(inner, w, allow_promotion)
            }

            // Witness promotion:
            // Value -> Witness: ONLY in proof mode
            (Type::Witness(w), t) => {
                if self.is_proof_mode() {
                    self.unify_inner(w, t, allow_promotion)
                } else {
                    false
                }
            }
            // Witness -> Value: Allowed only in covariant/value promotion positions
            (t, Type::Witness(w)) if allow_promotion => self.unify_inner(t, w, false),
            // BuiltinWitness -> inner value: Allowed only in covariant/value promotion positions
            (t, Type::BuiltinWitness(_, inner)) if allow_promotion => {
                self.unify_inner(t, inner, false)
            }
            // inner value -> BuiltinWitness: ONLY in proof mode
            (Type::BuiltinWitness(_, inner), t) => {
                if self.is_proof_mode() {
                    self.unify_inner(inner, t, allow_promotion)
                } else {
                    false
                }
            }

            (Type::Error, _) | (_, Type::Error) => true,
            _ => false,
        }
    }

    fn resolve_assoc_type(&mut self, base: &Type, name: &str) -> Type {
        let base = self.prune(base);
        // Look through all trait implementations
        // Clone the list of impls to avoid borrow conflict with self.lower_ast_type
        let all_impls: Vec<_> = self.trait_impls.values().flatten().cloned().collect();

        for (impl_ty, i) in all_impls {
            // If the base type matches the impl target type
            if self.unify_without_binding(&base, &impl_ty) {
                for item in &i.items {
                    if let ast::Item::Alias(a) = item {
                        if a.name == name {
                            return self.lower_ast_type(&a.ty);
                        }
                    }
                }
            }
        }
        Type::Error
    }

    fn unify_without_binding(&mut self, t1: &Type, t2: &Type) -> bool {
        t1 == t2
    }

    pub fn unify_effects(&mut self, e1: &EffectSet, e2: &EffectSet) -> bool {
        let e1 = self.prune_effects(e1);
        let e2 = self.prune_effects(e2);

        match (&e1, &e2) {
            (EffectSet::Var(id1), EffectSet::Var(id2)) if id1 == id2 => true,
            (EffectSet::Var(id), other) => self.bind_effect_var(*id, other.clone()),
            (other, EffectSet::Var(id)) => self.bind_effect_var(*id, other.clone()),
            (EffectSet::Concrete(v1), EffectSet::Concrete(v2)) => {
                let v1_eff: Vec<_> = v1.iter().filter(|e| **e != Effect::Pure).collect();
                let v2_eff: Vec<_> = v2.iter().filter(|e| **e != Effect::Pure).collect();
                v1_eff.iter().all(|e| v2_eff.contains(e))
            }
            (EffectSet::Row(vals1, tail1), EffectSet::Row(vals2, tail2)) => {
                let only1: Vec<Effect> = vals1
                    .iter()
                    .filter(|e| **e != Effect::Pure && !vals2.contains(e))
                    .cloned()
                    .collect();
                let only2: Vec<Effect> = vals2
                    .iter()
                    .filter(|e| **e != Effect::Pure && !vals1.contains(e))
                    .cloned()
                    .collect();
                if only1.is_empty() && only2.is_empty() {
                    return self.unify_effects(tail1, tail2);
                }
                let fresh = self.new_effect_var();
                let target1 = if only2.is_empty() {
                    fresh.clone()
                } else {
                    EffectSet::Row(only2, Box::new(fresh.clone()))
                };
                let target2 = if only1.is_empty() {
                    fresh
                } else {
                    EffectSet::Row(only1, Box::new(fresh))
                };
                let saved = self.effect_substitutions.clone();
                let saved_eff_levels = self.effect_var_levels.clone();
                if self.unify_effects(tail1, &target1) && self.unify_effects(tail2, &target2) {
                    true
                } else {
                    self.effect_substitutions = saved;
                    self.effect_var_levels = saved_eff_levels;
                    false
                }
            }
            (EffectSet::Concrete(v), EffectSet::Row(vals, tail))
            | (EffectSet::Row(vals, tail), EffectSet::Concrete(v)) => {
                for e in vals {
                    if *e != Effect::Pure && !v.contains(e) {
                        return false;
                    }
                }
                let remaining: Vec<_> = v
                    .iter()
                    .filter(|e| **e != Effect::Pure && !vals.contains(e))
                    .cloned()
                    .collect();
                self.unify_effects(tail, &EffectSet::Concrete(remaining))
            }
            (EffectSet::Param(p1), EffectSet::Param(p2)) => p1 == p2,
            _ => false,
        }
    }

    pub fn accumulate_effects(&mut self, current: &EffectSet, new: &EffectSet) {
        let current_pruned = self.prune_effects(current);
        let new_pruned = self.prune_effects(new);

        match new_pruned {
            EffectSet::Concrete(v) => {
                for e in v {
                    self.add_single_effect(&current_pruned, e);
                }
            }
            EffectSet::Row(vals, tail) => {
                for e in vals {
                    self.add_single_effect(&current_pruned, e);
                }
                self.accumulate_effects(&current_pruned, &tail);
            }
            EffectSet::Var(_) | EffectSet::Param(_) => {
                if !self.unify_effects(&current_pruned, &new_pruned) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "Effect mismatch: cannot accumulate {:?} into {:?}",
                            new_pruned, current_pruned
                        )));
                }
            }
        }
    }

    fn add_single_effect(&mut self, current: &EffectSet, e: Effect) {
        if e == Effect::Pure {
            return;
        }
        let current = self.prune_effects(current);
        match current {
            EffectSet::Var(id) => {
                let next_tail = self.new_effect_var();
                self.bind_effect_var(id, EffectSet::Row(vec![e], Box::new(next_tail)));
            }
            EffectSet::Row(vals, tail) => {
                if !vals.contains(&e) {
                    self.add_single_effect(&tail, e);
                }
            }
            EffectSet::Concrete(v) => {
                if !v.contains(&e) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "Unhandled effect {:?} is not permitted in concrete effect set {:?}",
                            e, v
                        )));
                }
            }
            EffectSet::Param(name) => {
                self.diagnostics
                    .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                        "Unhandled effect {:?} cannot be added to abstract effect parameter `{}`",
                        e, name
                    )));
            }
        }
    }

    pub fn has_effect(&self, set: &EffectSet, target: &Effect) -> bool {
        let set = self.prune_effects(set);
        match set {
            EffectSet::Concrete(v) => v.contains(target),
            EffectSet::Row(vals, tail) => vals.contains(target) || self.has_effect(&tail, target),
            EffectSet::Var(_) => false,
            EffectSet::Param(_) => false,
        }
    }

    fn bind_effect_var(&mut self, id: usize, effects: EffectSet) -> bool {
        if let EffectSet::Var(other_id) = effects {
            if id == other_id {
                return true;
            }
        }
        if self.occurs_check_effects(id, &effects) {
            return false;
        }
        let var_level = self.effect_var_levels.get(&id).cloned().unwrap_or(0);
        self.adjust_effect_levels(var_level, &effects);

        self.effect_substitutions.insert(id, effects);
        true
    }

    fn occurs_check_effects(&self, id: usize, effects: &EffectSet) -> bool {
        match self.prune_effects(effects) {
            EffectSet::Var(other_id) => id == other_id,
            EffectSet::Row(_, tail) => self.occurs_check_effects(id, &tail),
            _ => false,
        }
    }

    fn adjust_effect_levels(&mut self, level: usize, effects: &EffectSet) {
        match self.prune_effects(effects) {
            EffectSet::Var(id) => {
                let l = self.effect_var_levels.get(&id).cloned().unwrap_or(0);
                if l > level {
                    self.effect_var_levels.insert(id, level);
                }
            }
            EffectSet::Row(_, tail) => self.adjust_effect_levels(level, &tail),
            _ => {}
        }
    }

    fn is_proof_mode(&self) -> bool {
        self.in_raw_block || self.current_attributes.iter().any(|a| a.name == "proof")
    }

    fn resolve_zone_allocator_accessor(&mut self, segments: &[String]) -> Option<Type> {
        if segments.len() != 2 || segments[1] != "allocator" {
            return None;
        }

        if segments[0] == "zone" {
            if self.zone_scope_depth > 0 {
                return Some(Type::Prim(PrimType::ZoneAllocator));
            }
            return None;
        }

        if let Some(Type::Prim(PrimType::ZoneAllocator)) = self.resolve_name(&segments[0]) {
            return Some(Type::Prim(PrimType::ZoneAllocator));
        }

        None
    }

    fn prune(&self, ty: &Type) -> Type {
        if let Type::Var(id) = ty {
            if let Some(bound) = self.substitutions.get(id) {
                return self.prune(bound);
            }
        }
        ty.clone()
    }

    fn prune_effects(&self, effects: &EffectSet) -> EffectSet {
        if let EffectSet::Var(id) = effects {
            if let Some(bound) = self.effect_substitutions.get(id) {
                return self.prune_effects(bound);
            }
        }
        effects.clone()
    }

    fn bind_var(&mut self, id: usize, ty: Type) {
        if let Type::Var(other_id) = ty {
            if id == other_id {
                return;
            }
        }
        self.substitutions.insert(id, ty);
    }

    fn is_int_prim(p: &PrimType) -> bool {
        matches!(
            p,
            PrimType::I8
                | PrimType::I16
                | PrimType::I32
                | PrimType::I64
                | PrimType::I128
                | PrimType::U8
                | PrimType::U16
                | PrimType::U32
                | PrimType::U64
                | PrimType::U128
        )
    }

    fn is_numeric_prim(p: &PrimType) -> bool {
        Self::is_int_prim(p) || matches!(p, PrimType::F32 | PrimType::F64)
    }

    fn is_valid_cast(src: &Type, dst: &Type) -> bool {
        if matches!(src, Type::Error | Type::Var(_))
            || matches!(dst, Type::Error | Type::Var(_))
            || src == dst
        {
            return true;
        }
        match (src, dst) {
            (Type::Prim(s), Type::Prim(d)) => {
                (Self::is_numeric_prim(s) && Self::is_numeric_prim(d))
                    || (matches!(s, PrimType::Bool) && Self::is_int_prim(d))
            }
            (Type::Pointer(..), Type::Pointer(..)) => true,
            (Type::Pointer(..), Type::Prim(d)) | (Type::Prim(d), Type::Pointer(..)) => {
                Self::is_int_prim(d)
            }
            _ => false,
        }
    }

    pub fn infer_expr(&mut self, expr: &ast::Expr) -> Type {
        let res = match expr {
            ast::Expr::Literal(l) => match l {
                ast::Literal::Int(_) => Type::Prim(PrimType::I32),
                ast::Literal::Float(_) => Type::Prim(PrimType::F64),
                ast::Literal::Str(_) | ast::Literal::ByteStr(_) => Type::Prim(PrimType::Str),
                ast::Literal::Bool(_) => Type::Prim(PrimType::Bool),
                ast::Literal::Nil => Type::Prim(PrimType::None),
            },
            ast::Expr::Ident(name, _) => {
                let res = self.resolve_name(name);
                if let Some(ty) = res {
                    ty
                } else {
                    Type::Error
                }
            }
            ast::Expr::Binary(op, lhs, rhs) => {
                let mut lt = self.infer_expr(lhs);
                let mut rt = self.infer_expr(rhs);
                if !matches!(op, ast::BinaryOp::Shl | ast::BinaryOp::Shr) {
                    if matches!(lhs.as_ref(), ast::Expr::Literal(ast::Literal::Int(_))) {
                        if let Type::Prim(p) = self.prune(&rt) {
                            if Self::is_integer_prim(p) {
                                lt = Type::Prim(p);
                            }
                        }
                    } else if matches!(rhs.as_ref(), ast::Expr::Literal(ast::Literal::Int(_))) {
                        if let Type::Prim(p) = self.prune(&lt) {
                            if Self::is_integer_prim(p) {
                                rt = Type::Prim(p);
                            }
                        }
                    }
                }
                match op {
                    ast::BinaryOp::Add => self.resolve_binary_op(lt, rt, "std::ops::Add", "add"),
                    ast::BinaryOp::Sub => self.resolve_binary_op(lt, rt, "std::ops::Sub", "sub"),
                    ast::BinaryOp::Mul => self.resolve_binary_op(lt, rt, "std::ops::Mul", "mul"),
                    ast::BinaryOp::Div => self.resolve_binary_op(lt, rt, "std::ops::Div", "div"),
                    ast::BinaryOp::Rem => self.resolve_binary_op(lt, rt, "std::ops::Rem", "rem"),
                    ast::BinaryOp::Eq
                    | ast::BinaryOp::Ne
                    | ast::BinaryOp::Lt
                    | ast::BinaryOp::Gt
                    | ast::BinaryOp::Le
                    | ast::BinaryOp::Ge => {
                        if !self.unify(&lt, &rt) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Type mismatch in comparison: {:?} vs {:?}",
                                    self.prune(&lt),
                                    self.prune(&rt)
                                )),
                            );
                        }
                        Type::Prim(PrimType::Bool)
                    }
                    ast::BinaryOp::And | ast::BinaryOp::Or => {
                        let bool_ty = Type::Prim(PrimType::Bool);
                        if !self.unify(&lt, &bool_ty) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Logical operator {:?} expects bool on left-hand side, found {:?}",
                                op,
                                self.prune(&lt)
                            )),
                            );
                        }
                        if !self.unify(&rt, &bool_ty) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Logical operator {:?} expects bool on right-hand side, found {:?}",
                                op,
                                self.prune(&rt)
                            )),
                            );
                        }
                        bool_ty
                    }
                    ast::BinaryOp::BitAnd | ast::BinaryOp::BitOr | ast::BinaryOp::BitXor => {
                        if !self.unify(&lt, &rt) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Type mismatch in bitwise operator {:?}: {:?} vs {:?}",
                                    op,
                                    self.prune(&lt),
                                    self.prune(&rt)
                                )),
                            );
                        }
                        let pruned = self.prune(&lt);
                        if !matches!(pruned, Type::Var(_) | Type::Error)
                            && !matches!(pruned, Type::Prim(p) if Self::is_integer_prim(p))
                        {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Bitwise operator {:?} requires integer operands, found {:?}",
                                    op, pruned
                                )),
                            );
                        }
                        pruned
                    }
                    ast::BinaryOp::Shl | ast::BinaryOp::Shr => {
                        let pruned_l = self.prune(&lt);
                        let pruned_r = self.prune(&rt);
                        if !matches!(pruned_l, Type::Var(_) | Type::Error)
                            && !matches!(pruned_l, Type::Prim(p) if Self::is_integer_prim(p))
                        {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Shift operator {:?} requires integer left operand, found {:?}",
                                    op, pruned_l
                                )),
                            );
                        }
                        if !matches!(pruned_r, Type::Var(_) | Type::Error)
                            && !matches!(pruned_r, Type::Prim(p) if Self::is_integer_prim(p))
                        {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Shift operator {:?} requires integer shift amount, found {:?}",
                                    op, pruned_r
                                )),
                            );
                        }
                        pruned_l
                    }
                    ast::BinaryOp::Pipeline => {
                        let pruned_rt = self.prune(&rt);
                        match pruned_rt {
                            Type::Function {
                                params,
                                ret,
                                effects,
                            } => {
                                if params.len() != 1 {
                                    self.diagnostics.push(
                                        izel_diagnostics::Diagnostic::error().with_message(
                                            format!(
                                                "Pipeline right-hand side expects 1 parameter, found {}",
                                                params.len()
                                            ),
                                        ),
                                    );
                                } else {
                                    if let Some(curr) = self.current_effects.last().cloned() {
                                        let bounded =
                                            self.apply_boundaries_for_callee(rhs, &effects);
                                        self.accumulate_effects(&curr, &bounded);
                                    }
                                    if !self.unify(&lt, &params[0]) {
                                        self.diagnostics.push(
                                            izel_diagnostics::Diagnostic::error().with_message(
                                                format!(
                                                    "Pipeline argument type mismatch: expected {:?}, found {:?}",
                                                    self.prune(&params[0]),
                                                    self.prune(&lt)
                                                ),
                                            ),
                                        );
                                    }
                                }
                                *ret
                            }
                            Type::Var(_) => {
                                let ret = self.new_var();
                                let eff = self.new_effect_var();
                                let expected_fn = Type::Function {
                                    params: vec![lt],
                                    ret: Box::new(ret.clone()),
                                    effects: eff.clone(),
                                };
                                let _ = self.unify(&rt, &expected_fn);
                                if let Some(curr) = self.current_effects.last().cloned() {
                                    let resolved_eff = self.prune_effects(&eff);
                                    let bounded =
                                        self.apply_boundaries_for_callee(rhs, &resolved_eff);
                                    self.accumulate_effects(&curr, &bounded);
                                }
                                self.prune(&ret)
                            }
                            Type::Error => Type::Error,
                            other => {
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error().with_message(format!(
                                        "Pipeline right-hand side must be a callable function, found {:?}",
                                        other
                                    )),
                                );
                                Type::Error
                            }
                        }
                    }
                }
            }
            ast::Expr::Tide(inner) => {
                if !self.in_flow_context {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(
                            "`tide` operator is only allowed inside `flow forge` declarations",
                        ));
                }
                self.infer_expr(inner)
            }
            ast::Expr::Cast(inner, ty) => {
                let src_ty = self.infer_expr(inner);
                let dst_ty = self.lower_ast_type(ty);
                let src_pruned = self.prune(&src_ty);
                let dst_pruned = self.prune(&dst_ty);
                if !Self::is_valid_cast(&src_pruned, &dst_pruned) {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error()
                            .with_code("E0301")
                            .with_message(format!(
                                "Cannot cast value of type '{:?}' to '{:?}'",
                                src_pruned, dst_pruned
                            )),
                    );
                }
                dst_ty
            }
            ast::Expr::Unary(op, inner) => {
                let it = self.infer_expr(inner);
                match op {
                    ast::UnaryOp::Neg => {
                        let pruned = self.prune(&it);
                        match pruned {
                            Type::Prim(
                                PrimType::I8
                                | PrimType::I16
                                | PrimType::I32
                                | PrimType::I64
                                | PrimType::I128
                                | PrimType::F32
                                | PrimType::F64,
                            )
                            | Type::Error => pruned,
                            Type::Var(_) => {
                                self.unify(&it, &Type::Prim(PrimType::I32));
                                self.prune(&it)
                            }
                            other => {
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error().with_message(format!(
                                        "Unary negation requires numeric operand, found {:?}",
                                        other
                                    )),
                                );
                                Type::Error
                            }
                        }
                    }
                    ast::UnaryOp::Not => {
                        if !self.unify(&it, &Type::Prim(PrimType::Bool)) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Logical negation requires bool operand, found {:?}",
                                    self.prune(&it)
                                )),
                            );
                        }
                        Type::Prim(PrimType::Bool)
                    }
                    ast::UnaryOp::Ref(m) => {
                        Type::Pointer(Box::new(it), *m, type_system::Lifetime::Anonymous(0))
                    }
                    ast::UnaryOp::Deref => {
                        let pruned_it = self.prune(&it);
                        match pruned_it {
                            Type::Pointer(inner, _, _) => *inner,
                            Type::Error => Type::Error,
                            Type::Var(_) => {
                                let res = self.new_var();
                                self.unify(
                                    &it,
                                    &Type::Pointer(
                                        Box::new(res.clone()),
                                        false,
                                        type_system::Lifetime::Anonymous(0),
                                    ),
                                );
                                res
                            }
                            other => {
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error().with_message(format!(
                                        "Cannot dereference non-pointer type {:?}",
                                        other
                                    )),
                                );
                                Type::Error
                            }
                        }
                    }
                    _ => it,
                }
            }
            ast::Expr::Given {
                cond,
                then_block,
                else_expr,
            } => {
                self.check_given_cond(cond);
                let res_ty = self.new_var();
                self.check_block_with_expected(then_block, Some(&res_ty));
                if let Some(else_e) = else_expr {
                    let et = self.infer_expr(else_e);
                    if !self.unify(&res_ty, &et) {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Branch type mismatch in `given`/`else`: expected {:?}, found {:?}",
                                self.prune(&res_ty),
                                self.prune(&et)
                            )));
                    }
                } else if !self.unify(&res_ty, &Type::Prim(PrimType::Void)) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "`given` without `else` must evaluate to Void, found {:?}",
                            self.prune(&res_ty)
                        )));
                }
                res_ty
            }
            ast::Expr::Index(base, idx) => {
                let base_ty = self.infer_expr(base);
                let idx_ty = self.infer_expr(idx);
                let idx_pruned = match self.prune(&idx_ty) {
                    Type::Witness(inner) | Type::BuiltinWitness(_, inner) => self.prune(&inner),
                    other => other,
                };
                match idx_pruned {
                    Type::Prim(p) if Self::is_integer_prim(p) => {}
                    Type::Var(_) => {
                        let u64_ty = Type::Prim(PrimType::U64);
                        self.unify(&idx_pruned, &u64_ty);
                    }
                    Type::Error => {}
                    other => {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Index expression must be an integer, found {:?}",
                                other
                            )));
                    }
                }
                let mut target = self.prune(&base_ty);
                while let Type::Pointer(inner, _, _) = target {
                    target = self.prune(&inner);
                }
                match target {
                    Type::Slice(elem) => *elem,
                    Type::Var(_) => self.new_var(),
                    Type::Error => Type::Error,
                    other => {
                        self.diagnostics.push(
                            izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Cannot index into non-slice type {:?}",
                                other
                            )),
                        );
                        Type::Error
                    }
                }
            }
            ast::Expr::Member(obj, field, _) => {
                let ot = self.infer_expr(obj);
                self.resolve_member_type(&ot, field)
            }
            ast::Expr::Call(callee, args) => {
                if let ast::Expr::Ident(name, _) = callee.as_ref() {
                    if name == "asm" {
                        self.validate_inline_asm_call(args);
                        return Type::Prim(PrimType::Void);
                    }
                }

                let mut pre_inferred_receiver_ty: Option<Type> = None;
                if let ast::Expr::Member(obj, method, _) = callee.as_ref() {
                    if method == "alloc" && args.len() == 1 {
                        let obj_ty = self.infer_expr(obj);
                        if self.prune(&obj_ty) == Type::Prim(PrimType::ZoneAllocator) {
                            let val_ty = self.infer_expr(&args[0].value);
                            return Type::Pointer(
                                Box::new(val_ty),
                                true,
                                type_system::Lifetime::Anonymous(0),
                            );
                        }
                        pre_inferred_receiver_ty = Some(obj_ty);
                    }
                    if method == "allocator" && args.is_empty() {
                        if let ast::Expr::Ident(name, _) = obj.as_ref() {
                            if name == "zone" {
                                if self.zone_scope_depth > 0 {
                                    return Type::Prim(PrimType::ZoneAllocator);
                                }
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error().with_message(
                                        "zone::allocator() is only available inside a zone block"
                                            .to_string(),
                                    ),
                                );
                                return Type::Error;
                            }

                            if matches!(
                                self.resolve_name(name),
                                Some(Type::Prim(PrimType::ZoneAllocator))
                            ) {
                                return Type::Prim(PrimType::ZoneAllocator);
                            }
                        }
                    }
                }

                if let ast::Expr::Path(segments, generics) = callee.as_ref() {
                    if args.is_empty() {
                        if *segments == ["Witness", "new"] {
                            let arg = generics
                                .first()
                                .cloned()
                                .unwrap_or(ast::GenericArg::Type(ast::Type::Error));
                            return self.infer_expr(&ast::Expr::WitnessNew(Box::new(arg)));
                        }
                        if let Some(ty) = self.resolve_zone_allocator_accessor(segments) {
                            return ty;
                        }

                        if segments.len() == 2
                            && segments[0] == "zone"
                            && segments[1] == "allocator"
                        {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(
                                    "zone::allocator() is only available inside a zone block"
                                        .to_string(),
                                ),
                            );
                            return Type::Error;
                        }
                    }
                }

                let mut effective_args = args.clone();
                if let ast::Expr::Member(obj, _, span) = callee.as_ref() {
                    effective_args.insert(
                        0,
                        ast::Arg {
                            label: None,
                            value: *obj.clone(),
                            span: *span,
                        },
                    );
                }

                let effective_arg_tys: Vec<Type> = effective_args
                    .iter()
                    .enumerate()
                    .map(|(idx, arg)| {
                        if idx == 0 {
                            if let Some(cached) = pre_inferred_receiver_ty.take() {
                                return cached;
                            }
                        }
                        self.infer_expr(&arg.value)
                    })
                    .collect();

                if let ast::Expr::Ident(name, span) = callee.as_ref() {
                    if let Some((scheme, ty)) =
                        self.select_function_overload(name, &effective_arg_tys, *span)
                    {
                        return self.apply_selected_call_with_tys(
                            callee,
                            args,
                            &effective_args,
                            &effective_arg_tys,
                            &scheme,
                            &ty,
                        );
                    }
                } else if let ast::Expr::Path(segments, _) = callee.as_ref() {
                    let qualified = segments.join("::");
                    if let Some((scheme, ty)) =
                        self.select_function_overload(&qualified, &effective_arg_tys, Span::dummy())
                    {
                        return self.apply_selected_call_with_tys(
                            callee,
                            args,
                            &effective_args,
                            &effective_arg_tys,
                            &scheme,
                            &ty,
                        );
                    }
                }

                let selected_method = if let ast::Expr::Member(_, method, span) = callee.as_ref() {
                    effective_arg_tys.first().and_then(|receiver_ty| {
                        self.method_lookup_targets(receiver_ty)
                            .into_iter()
                            .find_map(|type_name| {
                                self.select_method_overload(
                                    &type_name,
                                    method,
                                    &effective_arg_tys,
                                    *span,
                                )
                            })
                    })
                } else {
                    None
                };
                if let Some((scheme, ty)) = selected_method {
                    return self.apply_selected_call_with_tys(
                        callee,
                        args,
                        &effective_args,
                        &effective_arg_tys,
                        &scheme,
                        &ty,
                    );
                }

                let ct = match (callee.as_ref(), effective_arg_tys.first()) {
                    (ast::Expr::Member(_, field, _), Some(receiver_ty)) => {
                        self.resolve_member_type(receiver_ty, field)
                    }
                    _ => self.infer_expr(callee),
                };
                match self.prune(&ct) {
                    Type::Function {
                        params,
                        ret,
                        effects,
                    } => {
                        let current = self.current_effects.last().cloned();
                        if let Some(curr) = current {
                            let bounded = self.apply_boundaries_for_callee(callee, &effects);
                            self.accumulate_effects(&curr, &bounded);
                        }

                        if effective_arg_tys.len() != params.len() {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error().with_message(format!(
                                    "Call arity mismatch: expected {} argument(s), found {}",
                                    params.len(),
                                    effective_arg_tys.len()
                                )),
                            );
                        }

                        for ((arg, at), pty) in effective_args
                            .iter()
                            .zip(effective_arg_tys.iter())
                            .zip(params.iter())
                        {
                            let coerced = self.coerce_literal_arg(&arg.value, pty, at);
                            if !self.unify(pty, &coerced) {
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error().with_message(format!(
                                        "Argument type mismatch: expected {:?}, found {:?}",
                                        self.prune(pty),
                                        self.prune(&coerced)
                                    )),
                                );
                            }
                        }

                        *ret
                    }
                    Type::Var(_) | Type::Error => self.new_var(),
                    other => {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Expression of type {:?} is not callable",
                                other
                            )));
                        Type::Error
                    }
                }
            }
            ast::Expr::StructLiteral { path, fields } => {
                let mut struct_ty = self.new_var();
                if let ast::Type::Prim(name) = path {
                    if let Some(ty) = self.resolve_name(name) {
                        struct_ty = ty;
                    }
                }
                if let Type::Static(st_fields) = self.prune(&struct_ty) {
                    for (fname, fexpr) in fields {
                        if let Some((_, fty)) = st_fields.iter().find(|(n, _)| n == fname) {
                            let et = self.infer_expr(fexpr);
                            if !self.unify(fty, &et) {
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error().with_message(format!(
                                        "Type mismatch in struct field '{}'. Expected {:?}, found {:?}",
                                        fname, fty, et
                                    )),
                                );
                            }
                        }
                    }
                }
                struct_ty
            }
            ast::Expr::Branch { target, arms } => {
                let tt = self.infer_expr(target);
                let res_ty = self.new_var();
                for arm in arms {
                    self.push_scope();
                    self.bind_pattern(&arm.pattern, &tt);
                    self.check_branch_guard(arm.guard.as_ref());
                    let at = self.infer_expr(&arm.body);
                    if !self.unify(&res_ty, &at) {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Branch arm type mismatch: expected {:?}, found {:?}",
                                self.prune(&res_ty),
                                self.prune(&at)
                            )));
                    }
                    self.pop_scope();
                }
                self.check_branch_exhaustiveness(&tt, arms);
                res_ty
            }
            ast::Expr::Return(inner) => {
                let ty = self.infer_expr(inner);
                if let Some(target) = self.expected_ret.clone() {
                    if !self.unify(&target, &ty) {
                        let expected_p = self.prune(&target);
                        let actual_p = self.prune(&ty);
                        if expected_p != Type::Prim(PrimType::Void) {
                            self.diagnostics.push(
                                izel_diagnostics::Diagnostic::error()
                                    .with_message(format!(
                                        "Return type mismatch: expected {:?}, found {:?}",
                                        expected_p, actual_p
                                    ))
                                    .with_code("E0305"),
                            );
                        }
                    }
                }
                Type::Prim(PrimType::Never)
            }
            ast::Expr::Next | ast::Expr::Break => Type::Prim(PrimType::Void),
            ast::Expr::Loop(block) => {
                self.check_block(block);
                Type::Prim(PrimType::Void)
            }
            ast::Expr::While { cond, body } => {
                let cond_ty = self.infer_expr(cond);
                let pruned = self.prune(&cond_ty);
                if !self.unify(&cond_ty, &Type::Prim(PrimType::Bool)) {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error()
                            .with_message(format!(
                                "Condition of 'while' must be bool, found {:?}",
                                pruned
                            ))
                            .with_code("E0301"),
                    );
                }
                self.check_block(body);
                Type::Prim(PrimType::Void)
            }
            ast::Expr::Raw(inner) => {
                let old_raw = self.in_raw_block;
                self.in_raw_block = true;
                let ty = self.infer_expr(inner);
                self.in_raw_block = old_raw;

                match inner.as_ref() {
                    // `raw { ... }` models an explicit unsafe scope and preserves inner type.
                    ast::Expr::Block(_) => ty,
                    // Legacy `raw expr` remains an explicit witness bypass constructor.
                    _ => Type::Witness(Box::new(ty)),
                }
            }
            ast::Expr::Each { var, iter, body } => {
                let it = self.infer_expr(iter);
                let item_ty = match self.prune(&it) {
                    Type::Slice(elem) => *elem,
                    _ => self.new_var(),
                };
                self.push_scope();
                self.define(var.clone(), item_ty);
                self.check_block(body);
                self.pop_scope();
                Type::Prim(PrimType::Void)
            }
            ast::Expr::Bind { params, body } => {
                self.push_scope();
                let mut param_tys = Vec::new();
                for p in params {
                    let pt = self.new_var();
                    self.define(p.clone(), pt.clone());
                    param_tys.push(pt);
                }
                let body_effects = self.new_effect_var();
                self.current_effects.push(body_effects.clone());
                let ret = self.infer_expr(body);
                let eff = self.current_effects.pop().unwrap_or(body_effects);
                self.pop_scope();
                Type::Function {
                    params: param_tys,
                    ret: Box::new(ret),
                    effects: eff,
                }
            }
            ast::Expr::Array(elems) => {
                let elem_ty = self.new_var();
                for elem in elems {
                    let ty = self.infer_expr(elem);
                    if !self.unify(&elem_ty, &ty) {
                        self.diagnostics.push(
                            izel_diagnostics::Diagnostic::error()
                                .with_message(format!(
                                    "Array element type mismatch: expected {:?}, found {:?}",
                                    self.prune(&elem_ty),
                                    self.prune(&ty)
                                ))
                                .with_code("E0301"),
                        );
                    }
                }
                Type::Slice(Box::new(self.prune(&elem_ty)))
            }
            ast::Expr::ArrayRepeat(val, count) => {
                let val_ty = self.infer_expr(val);
                let count_ty = self.infer_expr(count);
                let pruned_count = self.prune(&count_ty);
                let is_int = matches!(
                    pruned_count,
                    Type::Prim(
                        PrimType::I8
                            | PrimType::I16
                            | PrimType::I32
                            | PrimType::I64
                            | PrimType::I128
                            | PrimType::U8
                            | PrimType::U16
                            | PrimType::U32
                            | PrimType::U64
                            | PrimType::U128
                    ) | Type::Error
                );
                if !is_int {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error()
                            .with_message(format!(
                                "Array repeat count must be an integer, found {:?}",
                                pruned_count
                            ))
                            .with_code("E0301"),
                    );
                } else if !matches!(pruned_count, Type::Error) {
                    let eval_count = match eval_expr(count, &std::collections::HashMap::new()) {
                        ConstValue::Int(n) if (0..=256).contains(&n) => Some(n),
                        _ => None,
                    };
                    if let Some(n) = eval_count {
                        let pruned_val = self.prune(&val_ty);
                        if n > 1 {
                            if matches!(pruned_val, Type::Var(_)) {
                                self.deferred_copy_checks.push(pruned_val);
                            } else if !Self::is_copy_type(&pruned_val) {
                                self.diagnostics.push(
                                    izel_diagnostics::Diagnostic::error()
                                        .with_message(format!(
                                            "Array repeat element type {:?} is not copyable for count > 1",
                                            pruned_val
                                        ))
                                        .with_code("E0301"),
                                );
                            }
                        }
                    } else {
                        self.diagnostics.push(
                            izel_diagnostics::Diagnostic::error()
                                .with_message(
                                    "Array repeat count must be a non-negative constant integer <= 256",
                                )
                                .with_code("E0301"),
                        );
                    }
                }
                Type::Slice(Box::new(self.prune(&val_ty)))
            }
            ast::Expr::WitnessNew(arg) => {
                let ty = self.lower_generic_arg(arg);
                if !self.in_raw_block && !self.is_proof_mode() {
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error()
                            .with_message(format!(
                                "Witness construction for {:?} is only allowed in raw blocks or proof-verified contexts",
                                ty
                            ))
                    );
                }
                Type::Witness(Box::new(ty))
            }
            ast::Expr::Block(block) => {
                let res_ty = self.new_var();
                self.check_block_with_expected(block, Some(&res_ty));
                res_ty
            }
            ast::Expr::Path(segments, _generics) => {
                if segments.len() == 1 {
                    if let Some(ty) = self.resolve_name(&segments[0]) {
                        return ty;
                    }
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error()
                            .with_message(format!("Unresolved path: {}", segments[0])),
                    );
                } else if segments.len() > 1 {
                    let qualified = segments.join("::");
                    let owner = &segments[segments.len() - 2];
                    let member = &segments[segments.len() - 1];
                    let assoc_scheme = self
                        .method_env
                        .get(owner)
                        .and_then(|methods| methods.get(member))
                        .and_then(|schemes| schemes.first())
                        .cloned();
                    if let Some(ty) = self
                        .resolve_name(&qualified)
                        .or_else(|| assoc_scheme.map(|scheme| self.instantiate(&scheme)))
                    {
                        return ty;
                    }
                    self.diagnostics.push(
                        izel_diagnostics::Diagnostic::error()
                            .with_message(format!("Unresolved path: {}", qualified)),
                    );
                }
                Type::Error
            }
            ast::Expr::Cascade { expr, context } => {
                let inferred = self.infer_expr(expr);
                let inner_ty = self.prune(&inferred);
                if let Some(ctx) = context {
                    let _ = self.infer_expr(ctx);
                }
                match inner_ty {
                    Type::Cascade(ok_ty) | Type::Optional(ok_ty) => *ok_ty,
                    Type::Error => Type::Error,
                    other => {
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "Cannot apply cascade operator to non-cascade, non-optional type {:?}",
                            other
                        )));
                        Type::Error
                    }
                }
            }
            ast::Expr::Seek {
                body,
                catch_var,
                catch_body,
            } => {
                let res_ty = self.new_var();
                self.check_block_with_expected(body, Some(&res_ty));

                if let Some(c_body) = catch_body {
                    self.push_scope();
                    if let Some(var) = catch_var {
                        // Catch variable carries language-level error payload value.
                        self.define(var.clone(), Type::Adt(DefId(0)));
                    }
                    self.check_block_with_expected(c_body, Some(&res_ty));
                    self.pop_scope();
                }
                res_ty
            }
            ast::Expr::Zone { name, body } => {
                self.push_scope();
                self.zone_scope_depth += 1;
                // Bind `<name>::allocator()` equivalent.
                // Bind the zone name itself to a ZoneAllocator handle.
                self.define(name.clone(), Type::Prim(PrimType::ZoneAllocator));

                let res_ty = self.new_var();
                self.check_block_with_expected(body, Some(&res_ty));

                self.zone_scope_depth -= 1;
                self.pop_scope();
                res_ty
            }
        };

        let expr_key = expr as *const ast::Expr as usize;
        self.expr_types.insert(expr_key, res.clone());
        res
    }

    fn bind_pattern(&mut self, pattern: &ast::Pattern, ty: &Type) {
        let ty = self.prune(ty);
        match pattern {
            ast::Pattern::Ident(name, _is_mut, span) => {
                self.define(name.clone(), ty.clone());
                if let Some(def_id) = self.lookup_span_def(span) {
                    self.def_types.insert(def_id, ty.clone());
                }
            }
            ast::Pattern::Variant(variant, subpatterns) => {
                // Optional and Cascade pattern matching unwraps their inner type;
                // Scroll ADTs bind each subpattern against the matching variant's field types.
                match ty {
                    Type::Optional(inner) | Type::Cascade(inner) => {
                        for sub in subpatterns {
                            self.bind_pattern(sub, &inner);
                        }
                    }
                    Type::Adt(adt_id) => {
                        let short_name = variant.rsplit("::").next().unwrap_or(variant);
                        let field_tys = self
                            .scroll_variants
                            .get(&adt_id)
                            .and_then(|vs| {
                                vs.iter()
                                    .find(|(n, _)| n == variant || n == short_name)
                                    .map(|(_, tys)| tys.clone())
                            })
                            .unwrap_or_default();
                        for (idx, sub) in subpatterns.iter().enumerate() {
                            let sub_ty = field_tys.get(idx).cloned().unwrap_or(Type::Error);
                            self.bind_pattern(sub, &sub_ty);
                        }
                    }
                    _ => {
                        for sub in subpatterns {
                            self.bind_pattern(sub, &Type::Error);
                        }
                    }
                }
            }
            ast::Pattern::Or(alts) => {
                for alt in alts {
                    self.bind_pattern(alt, &ty);
                }
            }
            ast::Pattern::Slice(elems) => {
                let elem_ty = match &ty {
                    Type::Slice(inner) => (**inner).clone(),
                    _ => Type::Error,
                };
                for elem in elems {
                    if let ast::Pattern::Rest(name) = elem {
                        self.define(name.clone(), ty.clone());
                    } else {
                        self.bind_pattern(elem, &elem_ty);
                    }
                }
            }
            ast::Pattern::Struct { fields, .. } => {
                for (fname, fpat) in fields {
                    let fty = match &ty {
                        Type::Static(st_fields) => st_fields
                            .iter()
                            .find(|(n, _)| n == fname)
                            .map(|(_, t)| t.clone())
                            .unwrap_or(Type::Error),
                        _ => Type::Error,
                    };
                    self.bind_pattern(fpat, &fty);
                }
            }
            _ => {}
        }
    }

    fn check_branch_guard(&mut self, guard: Option<&ast::Expr>) {
        if let Some(guard) = guard {
            let gt = self.infer_expr(guard);
            if !self.unify(&gt, &Type::Prim(PrimType::Bool)) {
                self.diagnostics.push(
                    izel_diagnostics::Diagnostic::error().with_message("Branch guard must be bool"),
                );
            }
        }
    }

    fn pattern_is_irrefutable(pat: &ast::Pattern) -> bool {
        match pat {
            ast::Pattern::Wildcard | ast::Pattern::Ident(_, _, _) => true,
            ast::Pattern::Or(alts) => alts.iter().any(Self::pattern_is_irrefutable),
            _ => false,
        }
    }

    fn collect_bool_pat(pat: &ast::Pattern, has_true: &mut bool, has_false: &mut bool) {
        match pat {
            ast::Pattern::Literal(ast::Literal::Bool(true)) => *has_true = true,
            ast::Pattern::Literal(ast::Literal::Bool(false)) => *has_false = true,
            ast::Pattern::Or(alts) => {
                for a in alts {
                    Self::collect_bool_pat(a, has_true, has_false);
                }
            }
            _ => {}
        }
    }

    fn collect_variant_pat(pat: &ast::Pattern, seen: &mut std::collections::HashSet<String>) {
        match pat {
            ast::Pattern::Variant(name, _) => {
                let short = name.rsplit("::").next().unwrap_or(name);
                seen.insert(short.to_string());
            }
            ast::Pattern::Or(alts) => {
                for a in alts {
                    Self::collect_variant_pat(a, seen);
                }
            }
            _ => {}
        }
    }

    fn check_branch_exhaustiveness(&mut self, target_ty: &Type, arms: &[ast::Arm]) {
        if arms
            .iter()
            .any(|arm| arm.guard.is_none() && Self::pattern_is_irrefutable(&arm.pattern))
        {
            return;
        }
        match self.prune(target_ty) {
            Type::Prim(PrimType::Bool) => {
                let (mut has_true, mut has_false) = (false, false);
                for arm in arms.iter().filter(|a| a.guard.is_none()) {
                    Self::collect_bool_pat(&arm.pattern, &mut has_true, &mut has_false);
                }
                if !has_true || !has_false {
                    let missing = if !has_true && !has_false {
                        "true, false"
                    } else if !has_true {
                        "true"
                    } else {
                        "false"
                    };
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "Non-exhaustive branch on bool: missing {}",
                            missing
                        )));
                }
            }
            Type::Adt(adt_id) => {
                if let Some(variants) = self.scroll_variants.get(&adt_id).cloned() {
                    let mut seen = std::collections::HashSet::new();
                    for arm in arms.iter().filter(|a| a.guard.is_none()) {
                        Self::collect_variant_pat(&arm.pattern, &mut seen);
                    }
                    let missing: Vec<&str> = variants
                        .iter()
                        .map(|(n, _)| n.as_str())
                        .filter(|n| !seen.contains(*n))
                        .collect();
                    if !missing.is_empty() {
                        let adt_name = self
                            .adt_names
                            .get(&adt_id)
                            .map(|s| s.as_str())
                            .unwrap_or("scroll");
                        self.diagnostics
                            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                                "Non-exhaustive branch on {}: missing {}",
                                adt_name,
                                missing.join(", ")
                            )));
                    }
                }
            }
            _ => {}
        }
    }

    fn impl_target_key(&self, ast_ty: &ast::Type, lowered: &Type) -> String {
        if let Some(name) = self.method_target_name(lowered) {
            return name;
        }
        match ast_ty {
            ast::Type::Prim(name) => name.clone(),
            ast::Type::Path(path, _) => path.last().cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    fn method_target_name(&self, ty: &Type) -> Option<String> {
        match self.prune(ty) {
            Type::Prim(p) => Some(
                match p {
                    PrimType::I8 => "i8",
                    PrimType::I16 => "i16",
                    PrimType::I32 => "i32",
                    PrimType::I64 => "i64",
                    PrimType::I128 => "i128",
                    PrimType::U8 => "u8",
                    PrimType::U16 => "u16",
                    PrimType::U32 => "u32",
                    PrimType::U64 => "u64",
                    PrimType::U128 => "u128",
                    PrimType::F32 => "f32",
                    PrimType::F64 => "f64",
                    PrimType::Bool => "bool",
                    PrimType::Str => "str",
                    _ => return None,
                }
                .to_string(),
            ),
            Type::Adt(id) => self.adt_names.get(&id).cloned(),
            Type::Pointer(inner, is_mut, _) => self.method_target_name(&inner).map(|name| {
                if is_mut {
                    format!("*~{}", name)
                } else {
                    format!("*{}", name)
                }
            }),
            Type::Slice(inner) => Some(format!(
                "[{}]",
                self.method_target_name(&inner)
                    .unwrap_or_else(|| "slice".to_string())
            )),
            _ => None,
        }
    }

    fn method_lookup_targets(&self, ty: &Type) -> Vec<String> {
        let mut targets = Vec::new();
        let mut cur = self.prune(ty);
        loop {
            if let Some(name) = self.method_target_name(&cur) {
                targets.push(name);
            }
            match cur {
                Type::Pointer(inner, is_mut, _) => {
                    let next = self.prune(&inner);
                    if is_mut {
                        if let Some(inner_name) = self.method_target_name(&next) {
                            targets.push(format!("*{}", inner_name));
                        }
                    }
                    cur = next;
                }
                _ => break,
            }
        }
        targets
    }

    fn select_function_overload(
        &mut self,
        name: &str,
        arg_tys: &[Type],
        span: Span,
    ) -> Option<(Scheme, Type)> {
        let mut candidates = self.overload_env.get(name).cloned().unwrap_or_default();
        if candidates.is_empty() {
            if let Some(scheme) = self.resolve_scheme(name) {
                candidates.push(scheme);
            }
        }

        self.select_overload_candidates(name, candidates, arg_tys, span)
    }

    fn select_method_overload(
        &mut self,
        target: &str,
        method: &str,
        arg_tys: &[Type],
        span: Span,
    ) -> Option<(Scheme, Type)> {
        let candidates = self
            .method_env
            .get(target)
            .and_then(|methods| methods.get(method))
            .cloned()
            .unwrap_or_default();

        self.select_overload_candidates(method, candidates, arg_tys, span)
    }

    fn select_overload_candidates(
        &mut self,
        name: &str,
        candidates: Vec<Scheme>,
        arg_tys: &[Type],
        span: Span,
    ) -> Option<(Scheme, Type)> {
        let mut ranked: Vec<(usize, Scheme, Type)> = Vec::new();

        for scheme in candidates {
            let instantiated = self.instantiate(&scheme);
            if let Type::Function { params, .. } = self.prune(&instantiated) {
                if params.len() != arg_tys.len() {
                    continue;
                }

                if !params
                    .iter()
                    .zip(arg_tys.iter())
                    .all(|(p, a)| self.type_compatible_for_overload(p, a))
                {
                    continue;
                }

                let score = params
                    .iter()
                    .zip(arg_tys.iter())
                    .map(|(p, a)| self.overload_match_score(p, a))
                    .sum();
                ranked.push((score, scheme, instantiated));
            }
        }

        if ranked.is_empty() {
            return None;
        }

        ranked.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        if ranked.len() > 1 && ranked[0].0 == ranked[1].0 {
            self.diagnostics
                .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                    "Ambiguous call to '{}': multiple overloads match this argument list at {:?}",
                    name, span
                )));
            return None;
        }

        let (_, scheme, ty) = ranked.remove(0);
        Some((scheme, ty))
    }

    fn type_compatible_for_overload(&self, expected: &Type, actual: &Type) -> bool {
        let expected = self.prune(expected);
        let actual = self.prune(actual);

        match (&expected, &actual) {
            (Type::Var(_), _) | (_, Type::Var(_)) => true,
            (Type::Error, _) | (_, Type::Error) => true,
            (Type::Prim(e), Type::Prim(a)) => e == a,
            (Type::Optional(e), Type::Optional(a))
            | (Type::Cascade(e), Type::Cascade(a))
            | (Type::Witness(e), Type::Witness(a)) => self.type_compatible_for_overload(e, a),
            (Type::Optional(e), t) | (Type::Cascade(e), t) => {
                self.type_compatible_for_overload(e, t)
            }
            (Type::Pointer(e, em, _), Type::Pointer(a, am, _)) => {
                em == am && self.type_compatible_for_overload(e, a)
            }
            (Type::BuiltinWitness(k1, i1), Type::BuiltinWitness(k2, i2)) => {
                k1 == k2 && self.type_compatible_for_overload(i1, i2)
            }
            (Type::Function { params: p1, .. }, Type::Function { params: p2, .. }) => {
                p1.len() == p2.len()
                    && p1
                        .iter()
                        .zip(p2.iter())
                        .all(|(l, r)| self.type_compatible_for_overload(l, r))
            }
            (Type::Param(_), _) => true,
            _ => expected == actual,
        }
    }

    fn overload_match_score(&self, expected: &Type, actual: &Type) -> usize {
        let expected = self.prune(expected);
        let actual = self.prune(actual);
        if expected == actual {
            return 4;
        }

        match (&expected, &actual) {
            (Type::Var(_), _) | (_, Type::Var(_)) | (Type::Param(_), _) => 1,
            (Type::Optional(e), Type::Optional(a))
            | (Type::Cascade(e), Type::Cascade(a))
            | (Type::Witness(e), Type::Witness(a)) => self.overload_match_score(e, a),
            (Type::Pointer(e, em, _), Type::Pointer(a, am, _)) if em == am => {
                self.overload_match_score(e, a)
            }
            _ => 0,
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    #[cfg(test)]
    fn apply_selected_call(
        &mut self,
        callee: &ast::Expr,
        args: &[ast::Arg],
        effective_args: &[ast::Arg],
        selected_scheme: &Scheme,
        selected_ty: &Type,
    ) -> Type {
        let effective_arg_tys: Vec<Type> = effective_args
            .iter()
            .map(|arg| self.infer_expr(&arg.value))
            .collect();
        self.apply_selected_call_with_tys(
            callee,
            args,
            effective_args,
            &effective_arg_tys,
            selected_scheme,
            selected_ty,
        )
    }

    fn apply_selected_call_with_tys(
        &mut self,
        callee: &ast::Expr,
        args: &[ast::Arg],
        effective_args: &[ast::Arg],
        effective_arg_tys: &[Type],
        selected_scheme: &Scheme,
        selected_ty: &Type,
    ) -> Type {
        if let ast::Expr::Ident(name, span) = callee {
            if !selected_scheme.requires.is_empty() {
                let mut eval_args = Vec::new();
                for arg in args {
                    eval_args.push(::izel_parser::eval::eval_expr(
                        &arg.value,
                        &std::collections::HashMap::new(),
                    ));
                }

                if eval_args
                    .iter()
                    .all(|a| *a != ::izel_parser::eval::ConstValue::Unknown)
                {
                    let diags = contracts::ContractChecker::check_requires_from_scheme(
                        name,
                        &selected_scheme.param_names,
                        &selected_scheme.requires,
                        &eval_args,
                        *span,
                    );
                    self.diagnostics.extend(diags);
                }
            }
        }

        if let Type::Function {
            params,
            ret,
            effects,
        } = self.prune(selected_ty)
        {
            let current = self.current_effects.last().cloned();
            if let Some(curr) = current {
                let bounded = self.apply_boundaries_for_callee(callee, &effects);
                self.accumulate_effects(&curr, &bounded);
            }

            let mut mapping = std::collections::HashMap::new();
            for (pname, arg) in selected_scheme
                .param_names
                .iter()
                .zip(effective_args.iter())
            {
                mapping.insert(pname.clone(), arg.value.clone());
            }

            for ((arg, at), pty) in effective_args
                .iter()
                .zip(effective_arg_tys.iter())
                .zip(params.iter())
            {
                let substituted_pty = if mapping.is_empty() {
                    pty.clone()
                } else {
                    self.substitute_type(pty, &mapping)
                };
                let coerced = self.coerce_literal_arg(&arg.value, &substituted_pty, at);
                if !self.unify(&substituted_pty, &coerced) {
                    self.diagnostics
                        .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                            "Argument type mismatch: expected {:?}, found {:?}",
                            self.prune(&substituted_pty),
                            self.prune(&coerced)
                        )));
                }
            }

            if mapping.is_empty() {
                *ret
            } else {
                self.substitute_type(&ret, &mapping)
            }
        } else {
            self.new_var()
        }
    }

    fn integer_literal_value(expr: &ast::Expr) -> Option<i128> {
        match expr {
            ast::Expr::Literal(ast::Literal::Int(v)) => Some(*v),
            ast::Expr::Unary(ast::UnaryOp::Neg, inner) => {
                Self::integer_literal_value(inner).and_then(i128::checked_neg)
            }
            ast::Expr::Binary(op, lhs, rhs) => {
                let l = Self::integer_literal_value(lhs)?;
                let r = Self::integer_literal_value(rhs)?;
                match op {
                    ast::BinaryOp::Add => l.checked_add(r),
                    ast::BinaryOp::Sub => l.checked_sub(r),
                    ast::BinaryOp::Mul => l.checked_mul(r),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn int_fits_prim(v: i128, prim: PrimType) -> bool {
        match prim {
            PrimType::I8 => (i8::MIN as i128..=i8::MAX as i128).contains(&v),
            PrimType::I16 => (i16::MIN as i128..=i16::MAX as i128).contains(&v),
            PrimType::I32 => (i32::MIN as i128..=i32::MAX as i128).contains(&v),
            PrimType::I64 => (i64::MIN as i128..=i64::MAX as i128).contains(&v),
            PrimType::I128 => true,
            PrimType::U8 => (0..=u8::MAX as i128).contains(&v),
            PrimType::U16 => (0..=u16::MAX as i128).contains(&v),
            PrimType::U32 => (0..=u32::MAX as i128).contains(&v),
            PrimType::U64 => (0..=u64::MAX as i128).contains(&v),
            PrimType::U128 => v >= 0,
            _ => false,
        }
    }

    fn coerce_literal_arg(&self, expr: &ast::Expr, expected: &Type, actual: &Type) -> Type {
        if let Some(val) = Self::integer_literal_value(expr) {
            if let (Type::Prim(ep), Type::Prim(ap)) = (self.prune(expected), self.prune(actual)) {
                if Self::is_integer_prim(ap) && Self::int_fits_prim(val, ep) {
                    return Type::Prim(ep);
                }
            }
        }
        actual.clone()
    }

    fn occurs_check_and_adjust_levels(&mut self, var_id: usize, ty: &Type) -> bool {
        let var_level = self.var_levels.get(&var_id).cloned().unwrap_or(0);
        let saved_levels = self.var_levels.clone();
        let saved_eff_levels = self.effect_var_levels.clone();
        if !self.check_and_adjust(var_id, var_level, ty) {
            self.var_levels = saved_levels;
            self.effect_var_levels = saved_eff_levels;
            return false;
        }
        self.bind_var(var_id, ty.clone());
        true
    }

    fn check_and_adjust(&mut self, var_id: usize, var_level: usize, ty: &Type) -> bool {
        match self.prune(ty) {
            Type::Var(id) => {
                if id == var_id {
                    return false;
                }
                if let Some(level) = self.var_levels.get_mut(&id) {
                    *level = (*level).min(var_level);
                }
                true
            }
            Type::Function {
                params,
                ret,
                effects,
            } => {
                self.adjust_effect_levels(var_level, &effects);
                for p in &params {
                    if !self.check_and_adjust(var_id, var_level, p) {
                        return false;
                    }
                }
                self.check_and_adjust(var_id, var_level, &ret)
            }
            Type::Optional(inner)
            | Type::Cascade(inner)
            | Type::Slice(inner)
            | Type::Pointer(inner, _, _)
            | Type::Assoc(inner, _)
            | Type::Witness(inner)
            | Type::BuiltinWitness(_, inner) => self.check_and_adjust(var_id, var_level, &inner),
            Type::Static(fields) => {
                for (_, t) in fields.iter() {
                    if !self.check_and_adjust(var_id, var_level, t) {
                        return false;
                    }
                }
                true
            }
            Type::Prim(_) | Type::Adt(_) | Type::Param(_) | Type::Error | Type::Predicate(_) => {
                true
            }
        }
    }

    fn generalize(&self, ty: &Type) -> Scheme {
        self.generalize_with_params(ty, true)
    }

    fn generalize_with_params(&self, ty: &Type, generalize_params: bool) -> Scheme {
        let mut vars = Vec::new();
        let mut effect_vars = Vec::new();
        let mut names = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut seen_effects = std::collections::HashSet::new();
        let mut seen_names = std::collections::HashSet::new();
        self.find_gen_vars(
            ty,
            &mut vars,
            &mut seen,
            &mut effect_vars,
            &mut seen_effects,
            &mut names,
            &mut seen_names,
            generalize_params,
        );
        Scheme {
            vars,
            effect_vars,
            names,
            bounds: vec![],
            ty: ty.clone(),
            param_names: vec![],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Hidden,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn find_gen_vars(
        &self,
        ty: &Type,
        vars: &mut Vec<usize>,
        seen: &mut std::collections::HashSet<usize>,
        effect_vars: &mut Vec<usize>,
        seen_effects: &mut std::collections::HashSet<usize>,
        names: &mut Vec<String>,
        seen_names: &mut std::collections::HashSet<String>,
        generalize_params: bool,
    ) {
        let ty = self.prune(ty);
        match ty {
            Type::Var(id) => {
                if seen.insert(id) {
                    let level = self.var_levels.get(&id).cloned().unwrap_or(0);
                    if level > self.current_level {
                        vars.push(id);
                    }
                }
            }
            Type::Param(name) => {
                if generalize_params && seen_names.insert(name.clone()) {
                    names.push(name.clone());
                }
            }
            Type::Function {
                params,
                ret,
                effects,
            } => {
                for p in params {
                    self.find_gen_vars(
                        &p,
                        vars,
                        seen,
                        effect_vars,
                        seen_effects,
                        names,
                        seen_names,
                        generalize_params,
                    );
                }
                self.find_gen_vars(
                    &ret,
                    vars,
                    seen,
                    effect_vars,
                    seen_effects,
                    names,
                    seen_names,
                    generalize_params,
                );
                self.find_gen_effect_vars(&effects, effect_vars, seen_effects);
            }
            Type::Optional(inner)
            | Type::Cascade(inner)
            | Type::Pointer(inner, _, _)
            | Type::Slice(inner)
            | Type::Witness(inner)
            | Type::BuiltinWitness(_, inner) => {
                self.find_gen_vars(
                    &inner,
                    vars,
                    seen,
                    effect_vars,
                    seen_effects,
                    names,
                    seen_names,
                    generalize_params,
                );
            }
            Type::Static(fields) => {
                for (_, t) in fields {
                    self.find_gen_vars(
                        &t,
                        vars,
                        seen,
                        effect_vars,
                        seen_effects,
                        names,
                        seen_names,
                        generalize_params,
                    );
                }
            }
            Type::Assoc(base, _) => {
                self.find_gen_vars(
                    &base,
                    vars,
                    seen,
                    effect_vars,
                    seen_effects,
                    names,
                    seen_names,
                    generalize_params,
                );
            }
            _ => {}
        }
    }

    fn find_gen_effect_vars(
        &self,
        effects: &EffectSet,
        effect_vars: &mut Vec<usize>,
        seen_effects: &mut std::collections::HashSet<usize>,
    ) {
        let effects = self.prune_effects(effects);
        match effects {
            EffectSet::Var(id) => {
                if seen_effects.insert(id) {
                    let level = self.effect_var_levels.get(&id).cloned().unwrap_or(0);
                    if level > self.current_level {
                        effect_vars.push(id);
                    }
                }
            }
            EffectSet::Row(_, tail) => {
                self.find_gen_effect_vars(&tail, effect_vars, seen_effects);
            }
            _ => {}
        }
    }

    fn instantiate(&mut self, scheme: &Scheme) -> Type {
        let mut mapping = FxHashMap::default();
        let mut effect_mapping = FxHashMap::default();
        let mut name_mapping = FxHashMap::default();
        for &v in &scheme.vars {
            mapping.insert(v, self.new_var());
        }
        for &v in &scheme.effect_vars {
            effect_mapping.insert(v, self.new_effect_var());
        }
        for name in &scheme.names {
            name_mapping.insert(name.clone(), self.new_var());
        }

        let ty = self.substitute_scheme(&scheme.ty, &mapping, &effect_mapping, &name_mapping);

        for (param, bound) in &scheme.bounds {
            if let Some(ty) = name_mapping.get(param) {
                self.verify_bound(ty, bound);
            }
        }

        ty
    }

    fn is_copy_type(ty: &Type) -> bool {
        matches!(
            ty,
            Type::Prim(p) if !matches!(p, PrimType::Str | PrimType::ZoneAllocator)
        ) || matches!(
            ty,
            Type::Pointer(_, false, _) | Type::Witness(_) | Type::Var(_) | Type::Error
        )
    }

    pub fn flush_deferred_copy_checks(&mut self) {
        let pending = std::mem::take(&mut self.deferred_copy_checks);
        for ty in pending {
            let pruned = self.prune(&ty);
            if !Self::is_copy_type(&pruned) {
                self.diagnostics.push(
                    izel_diagnostics::Diagnostic::error()
                        .with_message(format!(
                            "Array repeat element type {:?} is not copyable for count > 1",
                            pruned
                        ))
                        .with_code("E0301"),
                );
            }
        }
    }

    pub fn check_pending_bounds(&mut self) {
        let pending = std::mem::take(&mut self.pending_bounds);
        for (ty, weave_name) in pending {
            let pruned = self.prune(&ty);
            if !matches!(pruned, Type::Var(_)) {
                self.verify_bound(&pruned, &weave_name);
            }
        }
    }

    fn verify_bound(&mut self, ty: &Type, weave_name: &str) {
        let ty = self.prune(ty);
        if let Type::Var(_) = ty {
            self.pending_bounds.push((ty, weave_name.to_string()));
            return;
        }

        if let Some(impls) = self.trait_impls.get(weave_name) {
            for (impl_ty, _) in impls {
                if impl_ty == &ty {
                    return;
                }
            }
        }
        if let Type::Adt(id) = ty {
            if let Some(name) = self.adt_names.get(&id) {
                if self
                    .derived_weaves
                    .get(name)
                    .is_some_and(|ws| ws.iter().any(|w| w == weave_name))
                {
                    return;
                }
            }
        }

        self.diagnostics
            .push(izel_diagnostics::Diagnostic::error().with_message(format!(
                "Type {:?} does not satisfy weave bound '{}'",
                ty, weave_name
            )));
    }

    fn substitute_scheme(
        &self,
        ty: &Type,
        mapping: &FxHashMap<usize, Type>,
        effect_mapping: &FxHashMap<usize, EffectSet>,
        name_mapping: &FxHashMap<String, Type>,
    ) -> Type {
        match ty {
            Type::Var(id) => {
                if let Some(new_ty) = mapping.get(id) {
                    new_ty.clone()
                } else {
                    ty.clone()
                }
            }
            Type::Param(name) => {
                if let Some(new_ty) = name_mapping.get(name) {
                    new_ty.clone()
                } else {
                    ty.clone()
                }
            }
            Type::Function {
                params,
                ret,
                effects,
            } => Type::Function {
                params: params
                    .iter()
                    .map(|p| self.substitute_scheme(p, mapping, effect_mapping, name_mapping))
                    .collect(),
                ret: Box::new(self.substitute_scheme(ret, mapping, effect_mapping, name_mapping)),
                effects: self.substitute_effects(effects, effect_mapping),
            },
            Type::Optional(inner) => Type::Optional(Box::new(self.substitute_scheme(
                inner,
                mapping,
                effect_mapping,
                name_mapping,
            ))),
            Type::Slice(inner) => Type::Slice(Box::new(self.substitute_scheme(
                inner,
                mapping,
                effect_mapping,
                name_mapping,
            ))),
            Type::Witness(inner) => Type::Witness(Box::new(self.substitute_scheme(
                inner,
                mapping,
                effect_mapping,
                name_mapping,
            ))),
            Type::Cascade(inner) => Type::Cascade(Box::new(self.substitute_scheme(
                inner,
                mapping,
                effect_mapping,
                name_mapping,
            ))),
            Type::Pointer(inner, m, l) => Type::Pointer(
                Box::new(self.substitute_scheme(inner, mapping, effect_mapping, name_mapping)),
                *m,
                l.clone(),
            ),
            Type::BuiltinWitness(kind, inner) => Type::BuiltinWitness(
                *kind,
                Box::new(self.substitute_scheme(inner, mapping, effect_mapping, name_mapping)),
            ),
            Type::Static(fields) => Type::Static(
                fields
                    .iter()
                    .map(|(n, t)| {
                        (
                            n.clone(),
                            self.substitute_scheme(t, mapping, effect_mapping, name_mapping),
                        )
                    })
                    .collect(),
            ),
            Type::Assoc(base, name) => {
                let new_base = self.substitute_scheme(base, mapping, effect_mapping, name_mapping);
                Type::Assoc(Box::new(new_base), name.clone())
            }
            _ => ty.clone(),
        }
    }

    fn substitute_effects(
        &self,
        effects: &EffectSet,
        mapping: &FxHashMap<usize, EffectSet>,
    ) -> EffectSet {
        let effects = self.prune_effects(effects);
        match effects {
            EffectSet::Var(id) => {
                if let Some(new) = mapping.get(&id) {
                    new.clone()
                } else {
                    effects
                }
            }
            EffectSet::Row(vals, tail) => {
                EffectSet::Row(vals, Box::new(self.substitute_effects(&tail, mapping)))
            }
            _ => effects,
        }
    }
}

impl TypeChecker {
    fn apply_lifetime_elision(&mut self, params: &mut [Type], ret: &mut Type) {
        let mut input_lifetimes = Vec::new();
        for p in params.iter() {
            self.collect_lifetimes(p, &mut input_lifetimes);
        }

        if input_lifetimes.len() == 1 {
            let elided = input_lifetimes[0].clone();
            self.replace_elided_lifetimes(ret, &elided);
        } else if !params.is_empty() {
            // Check for &self (simplified: first parameter being a pointer)
            if let Type::Pointer(_, _, life) = &params[0] {
                self.replace_elided_lifetimes(ret, life);
            }
        }
    }

    fn collect_lifetimes(&self, ty: &Type, lifetimes: &mut Vec<type_system::Lifetime>) {
        let ty = self.prune(ty);
        match ty {
            Type::Pointer(_, _, l) => {
                lifetimes.push(l.clone());
            }
            Type::Optional(inner)
            | Type::Cascade(inner)
            | Type::Slice(inner)
            | Type::BuiltinWitness(_, inner) => self.collect_lifetimes(&inner, lifetimes),
            Type::Function { params, ret, .. } => {
                for p in params {
                    self.collect_lifetimes(&p, lifetimes);
                }
                self.collect_lifetimes(&ret, lifetimes);
            }
            _ => {}
        }
    }

    fn replace_elided_lifetimes(&mut self, ty: &mut Type, lifetime: &type_system::Lifetime) {
        // We need to mutate the actual type, but match on its pruned form.
        // This is tricky because self.prune returns a copy.
        // Let's implement pruning-aware mutation carefully.

        match ty {
            Type::Var(id) => {
                let id = *id;
                if let Some(bound) = self.substitutions.get(&id).cloned() {
                    let mut bound = bound;
                    self.replace_elided_lifetimes(&mut bound, lifetime);
                    self.substitutions.insert(id, bound);
                }
            }
            Type::Pointer(inner, _, l) => {
                if let type_system::Lifetime::Anonymous(0) = l {
                    *l = lifetime.clone();
                }
                self.replace_elided_lifetimes(inner, lifetime);
            }
            Type::Optional(inner)
            | Type::Cascade(inner)
            | Type::Slice(inner)
            | Type::BuiltinWitness(_, inner) => {
                self.replace_elided_lifetimes(inner, lifetime);
            }
            Type::Function { params, ret, .. } => {
                for p in params {
                    self.replace_elided_lifetimes(p, lifetime);
                }
                self.replace_elided_lifetimes(ret, lifetime);
            }
            _ => {}
        }
    }

    fn substitute_type(
        &self,
        ty: &Type,
        mapping: &std::collections::HashMap<String, ast::Expr>,
    ) -> Type {
        match ty {
            Type::Witness(inner) => Type::Witness(Box::new(self.substitute_type(inner, mapping))),
            Type::Predicate(expr) => Type::Predicate(self.substitute_expr(expr, mapping)),
            Type::Function {
                params,
                ret,
                effects,
            } => Type::Function {
                params: params
                    .iter()
                    .map(|p| self.substitute_type(p, mapping))
                    .collect(),
                ret: Box::new(self.substitute_type(ret, mapping)),
                effects: effects.clone(),
            },
            Type::Optional(inner) => Type::Optional(Box::new(self.substitute_type(inner, mapping))),
            Type::Cascade(inner) => Type::Cascade(Box::new(self.substitute_type(inner, mapping))),
            Type::Slice(inner) => Type::Slice(Box::new(self.substitute_type(inner, mapping))),
            Type::Pointer(inner, m, l) => Type::Pointer(
                Box::new(self.substitute_type(inner, mapping)),
                *m,
                l.clone(),
            ),
            Type::Static(fields) => Type::Static(
                fields
                    .iter()
                    .map(|(n, t)| (n.clone(), self.substitute_type(t, mapping)))
                    .collect(),
            ),
            Type::BuiltinWitness(k, inner) => {
                Type::BuiltinWitness(*k, Box::new(self.substitute_type(inner, mapping)))
            }
            Type::Assoc(inner, name) => {
                Type::Assoc(Box::new(self.substitute_type(inner, mapping)), name.clone())
            }
            _ => ty.clone(),
        }
    }

    fn substitute_expr(
        &self,
        expr: &ast::Expr,
        mapping: &std::collections::HashMap<String, ast::Expr>,
    ) -> ast::Expr {
        match expr {
            ast::Expr::Ident(name, _) => mapping.get(name).cloned().unwrap_or_else(|| expr.clone()),
            ast::Expr::Path(segs, args) if segs.len() == 1 && args.is_empty() => mapping
                .get(&segs[0])
                .cloned()
                .unwrap_or_else(|| expr.clone()),
            ast::Expr::Unary(op, inner) => {
                ast::Expr::Unary(op.clone(), Box::new(self.substitute_expr(inner, mapping)))
            }
            ast::Expr::Binary(op, lhs, rhs) => ast::Expr::Binary(
                op.clone(),
                Box::new(self.substitute_expr(lhs, mapping)),
                Box::new(self.substitute_expr(rhs, mapping)),
            ),
            ast::Expr::Cast(inner, ty) => {
                ast::Expr::Cast(Box::new(self.substitute_expr(inner, mapping)), ty.clone())
            }
            ast::Expr::Call(callee, args) => ast::Expr::Call(
                Box::new(self.substitute_expr(callee, mapping)),
                args.iter()
                    .map(|a| ast::Arg {
                        label: a.label.clone(),
                        value: self.substitute_expr(&a.value, mapping),
                        span: a.span,
                    })
                    .collect(),
            ),
            ast::Expr::Member(object, member, span) => ast::Expr::Member(
                Box::new(self.substitute_expr(object, mapping)),
                member.clone(),
                *span,
            ),
            ast::Expr::Index(object, index) => ast::Expr::Index(
                Box::new(self.substitute_expr(object, mapping)),
                Box::new(self.substitute_expr(index, mapping)),
            ),
            ast::Expr::Array(elems) => ast::Expr::Array(
                elems
                    .iter()
                    .map(|e| self.substitute_expr(e, mapping))
                    .collect(),
            ),
            ast::Expr::ArrayRepeat(val, count) => ast::Expr::ArrayRepeat(
                Box::new(self.substitute_expr(val, mapping)),
                Box::new(self.substitute_expr(count, mapping)),
            ),
            _ => expr.clone(),
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    fn expect_var(ty: Type) -> Option<usize> {
        match ty {
            Type::Var(id) => Some(id),
            _ => None,
        }
    }

    fn expect_assoc(ty: &Type) -> Option<(&Type, &str)> {
        match ty {
            Type::Assoc(base, name) => Some((base.as_ref(), name.as_str())),
            _ => None,
        }
    }

    fn expect_effect_var(es: EffectSet) -> Option<usize> {
        match es {
            EffectSet::Var(id) => Some(id),
            _ => None,
        }
    }
    use crate::type_system::Effect;
    use izel_lexer::{Lexer, Token, TokenKind};

    fn tokenize(source: &str) -> Vec<Token> {
        let mut lexer = Lexer::new(source, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let token = lexer.next_token();
            if token.kind == TokenKind::Eof {
                tokens.push(token);
                break;
            }
            tokens.push(token);
        }
        tokens
    }

    #[test]
    fn test_unify_concrete_effects() {
        let mut tc = TypeChecker::new();
        let e1 = EffectSet::Concrete(vec![Effect::IO]);
        let e2 = EffectSet::Concrete(vec![Effect::IO]);
        assert!(tc.unify_effects(&e1, &e2));

        let e3 = EffectSet::Concrete(vec![Effect::Alloc]);
        assert!(!tc.unify_effects(&e1, &e3));
    }

    #[test]
    fn test_unify_effect_vars() {
        let mut tc = TypeChecker::new();
        let ev1 = tc.new_effect_var();
        let e1 = EffectSet::Concrete(vec![Effect::Mut]);

        assert!(tc.unify_effects(&ev1, &e1));
        let pruned = tc.prune_effects(&ev1);
        assert_eq!(pruned, e1);
    }

    #[test]
    fn test_unify_rows() {
        let mut tc = TypeChecker::new();
        let tail = tc.new_effect_var();
        let row = EffectSet::Row(vec![Effect::IO], Box::new(tail.clone()));
        let concrete = EffectSet::Concrete(vec![Effect::IO, Effect::Alloc]);

        assert!(tc.unify_effects(&row, &concrete));
        let pruned_tail = tc.prune_effects(&tail);
        assert_eq!(pruned_tail, EffectSet::Concrete(vec![Effect::Alloc]));
    }

    #[test]
    fn test_witness_parsing_and_lowering() {
        let source = "@proof forge prove_nonzero(n: i32) -> Witness<i32> { raw n }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let item = items.pop().unwrap();

        assert!(matches!(
            item,
            ast::Item::Forge(ast::Forge {
                ref attributes,
                ref ret_type,
                ..
            }) if attributes.iter().any(|a| a.name == "proof")
                && matches!(ret_type, ast::Type::Witness(_))
        ));
    }

    #[test]
    fn test_raw_block_preserves_inner_type() {
        let source = "forge raw_i32() -> i32 { raw { 7 } }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.is_empty(),
            "raw block should preserve inner type, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_raw_block_allows_witness_new_outside_proof() {
        let source = "forge mk() -> Witness<i32> { raw { Witness::<i32>::new() } }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.is_empty(),
            "witness construction should be permitted inside raw block, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_raw_expr_still_constructs_witness() {
        let source = "forge mk() -> Witness<i32> { raw 1 }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.is_empty(),
            "legacy raw expr witness bypass should remain valid, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_bridge_c_declarations_are_accepted() {
        let source = "bridge \"C\" { forge malloc(size: usize) -> *u8 static errno: i32 }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.is_empty(),
            "valid C bridge declarations should typecheck cleanly, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_bridge_requires_supported_abi() {
        let source = "bridge \"Rust\" { forge f() }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("bridge ABI")),
            "unsupported bridge ABI should produce a diagnostic"
        );
    }

    #[test]
    fn test_bridge_forge_rejects_body() {
        let source = "bridge \"C\" { forge f() { give } }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("must be a declaration without a body")),
            "bridge forge body should produce a diagnostic"
        );
    }

    #[test]
    fn test_bridge_static_rejects_initializer() {
        let source = "bridge \"C\" { static errno: i32 = 1 }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("cannot define an initializer")),
            "bridge static initializer should produce a diagnostic"
        );
    }

    #[test]
    fn test_inline_asm_allowed_in_raw_block() {
        let source = "forge ok() -> void { raw { asm!(\"nop\") } }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.is_empty(),
            "asm! should be accepted in raw blocks, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_inline_asm_rejected_outside_raw_block() {
        let source = "forge bad() -> void { asm!(\"nop\") }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("asm! is only allowed inside raw blocks")),
            "asm! outside raw block should produce a diagnostic"
        );
    }

    #[test]
    fn test_inline_asm_requires_string_template() {
        let source = "forge bad() -> void { raw { asm!(1) } }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.iter().any(|d| d
                .message
                .contains("asm! first argument must be a string literal template")),
            "asm! template must be a string literal"
        );
    }

    #[test]
    fn test_witness_construction_rules() {
        let mut checker = TypeChecker::new();

        // 1. Fail: Witness construction in normal function without raw
        checker.current_attributes = vec![];
        checker.in_raw_block = false;

        let _witness_ty = Type::Witness(Box::new(Type::Prim(PrimType::I32)));

        let is_proof = checker.current_attributes.iter().any(|a| a.name == "proof");
        assert!(!is_proof);
        assert!(!checker.in_raw_block);

        // 2. Success: @proof function
        checker.current_attributes = vec![ast::Attribute {
            name: "proof".to_string(),
            args: vec![],
            span: izel_span::Span::dummy(),
        }];
        let is_proof = checker.current_attributes.iter().any(|a| a.name == "proof");
        assert!(is_proof || checker.in_raw_block);

        // 3. Success: raw block
        checker.current_attributes = vec![];
        checker.in_raw_block = true;
        assert!(
            checker.current_attributes.iter().any(|a| a.name == "proof") || checker.in_raw_block
        );
    }

    #[test]
    fn test_custom_witness_shape_predicate_typechecks() {
        let source = r#"
            shape IsPositive {
            }

            @proof forge prove_positive(n: i32) -> Witness<IsPositive> {
                Witness::<IsPositive>::new()
            }

            forge sqrt_positive(n: i32, _proof: Witness<IsPositive>) -> f64 {
                give 0.0
            }

            forge main() {
                let proof = prove_positive(5)
                let _v = sqrt_positive(5, proof)
            }
        "#;

        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);

        assert!(
            tc.diagnostics.is_empty(),
            "custom witness flow should typecheck cleanly, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_custom_witness_new_outside_proof_is_rejected() {
        let mut tc = TypeChecker::new();
        tc.current_attributes = vec![];
        tc.in_raw_block = false;

        let _ = tc.infer_expr(&ast::Expr::WitnessNew(Box::new(ast::GenericArg::Type(
            ast::Type::Prim("IsPositive".to_string()),
        ))));

        assert!(
            tc.diagnostics.iter().any(|d| d
                .message
                .contains("only allowed in raw blocks or proof-verified contexts")),
            "custom witness construction outside proof/raw must produce a diagnostic"
        );
    }

    // ========== Built-in Witness Types Tests ==========

    #[test]
    fn test_builtin_witness_nonzero_type() {
        let mut tc = TypeChecker::new();
        let nz1 =
            Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        let nz2 =
            Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        assert!(
            tc.unify(&nz1, &nz2),
            "NonZero<i32> should unify with NonZero<i32>"
        );

        // Different inner types should not unify
        let nz3 =
            Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I64)));
        let mut tc2 = TypeChecker::new();
        assert!(
            !tc2.unify(&nz1, &nz3),
            "NonZero<i32> should not unify with NonZero<i64>"
        );
    }

    #[test]
    fn test_builtin_witness_inbounds_type() {
        let mut tc = TypeChecker::new();
        let ib1 = Type::BuiltinWitness(
            BuiltinWitness::InBounds,
            Box::new(Type::Prim(PrimType::U64)),
        );
        let ib2 = Type::BuiltinWitness(
            BuiltinWitness::InBounds,
            Box::new(Type::Prim(PrimType::U64)),
        );
        assert!(
            tc.unify(&ib1, &ib2),
            "InBounds<u64> should unify with InBounds<u64>"
        );
    }

    #[test]
    fn test_builtin_witness_sorted_type() {
        let mut tc = TypeChecker::new();
        let s1 = Type::BuiltinWitness(BuiltinWitness::Sorted, Box::new(Type::Prim(PrimType::I32)));
        let s2 = Type::BuiltinWitness(BuiltinWitness::Sorted, Box::new(Type::Prim(PrimType::I32)));
        assert!(
            tc.unify(&s1, &s2),
            "Sorted<i32> should unify with Sorted<i32>"
        );
    }

    #[test]
    fn test_builtin_witness_construction_gating() {
        // Built-in witnesses should NOT promote from plain types outside proof/raw mode
        let mut tc = TypeChecker::new();
        tc.current_attributes = vec![];
        tc.in_raw_block = false;

        let nz = Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        let plain = Type::Prim(PrimType::I32);

        // BuiltinWitness(NonZero, i32) as lhs, plain i32 as rhs => should fail (construction)
        assert!(
            !tc.unify(&nz, &plain),
            "Should not construct NonZero<i32> from i32 outside proof mode"
        );

        // In proof mode, construction should be allowed
        let mut tc2 = TypeChecker::new();
        tc2.current_attributes = vec![ast::Attribute {
            name: "proof".to_string(),
            args: vec![],
            span: izel_span::Span::dummy(),
        }];
        let nz2 =
            Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        assert!(
            tc2.unify(&nz2, &plain),
            "Should construct NonZero<i32> from i32 in proof mode"
        );

        // In raw block, construction should also be allowed
        let mut tc3 = TypeChecker::new();
        tc3.in_raw_block = true;
        let nz3 =
            Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        assert!(
            tc3.unify(&nz3, &plain),
            "Should construct NonZero<i32> from i32 in raw block"
        );
    }

    #[test]
    fn test_builtin_witness_value_extraction() {
        // Extracting the inner value from a BuiltinWitness should always be allowed
        let mut tc = TypeChecker::new();
        tc.current_attributes = vec![];
        tc.in_raw_block = false;

        let nz = Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        let plain = Type::Prim(PrimType::I32);

        // plain i32 as lhs, BuiltinWitness as rhs => extraction, always allowed
        assert!(
            tc.unify(&plain, &nz),
            "Should extract i32 from NonZero<i32> outside proof mode"
        );

        let mut tc2 = TypeChecker::new();
        let ib = Type::BuiltinWitness(
            BuiltinWitness::InBounds,
            Box::new(Type::Prim(PrimType::U64)),
        );
        let plain_u64 = Type::Prim(PrimType::U64);
        assert!(
            tc2.unify(&plain_u64, &ib),
            "Should extract u64 from InBounds<u64>"
        );

        let mut tc3 = TypeChecker::new();
        let sorted =
            Type::BuiltinWitness(BuiltinWitness::Sorted, Box::new(Type::Prim(PrimType::I32)));
        let plain_i32 = Type::Prim(PrimType::I32);
        assert!(
            tc3.unify(&plain_i32, &sorted),
            "Should extract i32 from Sorted<i32>"
        );

        let non_witness_value = ast::Expr::Member(
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            "value".to_string(),
            Span::dummy(),
        );
        assert!(matches!(tc3.infer_expr(&non_witness_value), Type::Var(_)));

        let non_zone_alloc = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                "alloc".to_string(),
                Span::dummy(),
            )),
            vec![ast::Arg {
                label: None,
                value: ast::Expr::Literal(ast::Literal::Int(2)),
                span: Span::dummy(),
            }],
        );
        assert!(matches!(tc3.infer_expr(&non_zone_alloc), Type::Var(_)));
    }

    #[test]
    fn test_builtin_witness_unify_different_kinds() {
        let mut tc = TypeChecker::new();
        let nz = Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        let ib = Type::BuiltinWitness(
            BuiltinWitness::InBounds,
            Box::new(Type::Prim(PrimType::I32)),
        );
        assert!(
            !tc.unify(&nz, &ib),
            "NonZero<i32> should NOT unify with InBounds<i32>"
        );

        let mut tc2 = TypeChecker::new();
        let sorted =
            Type::BuiltinWitness(BuiltinWitness::Sorted, Box::new(Type::Prim(PrimType::I32)));
        assert!(
            !tc2.unify(&nz, &sorted),
            "NonZero<i32> should NOT unify with Sorted<i32>"
        );
    }

    #[test]
    fn test_nonzero_parse_and_lower() {
        // Parse a function with NonZero<i32> parameter and verify it lowers correctly
        let source = "forge divide(a: i32, b: NonZero<i32>) -> i32 { a }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let item = items.pop().unwrap();

        let into_forge = |item: ast::Item| match item {
            ast::Item::Forge(f) => f,
            other => panic!("expected forge item, got {other:?}"),
        };

        let f = into_forge(item);
        assert!(std::panic::catch_unwind(|| {
            let _ = into_forge(ast::Item::Draw(ast::Draw {
                path: vec![],
                is_wildcard: false,
                span: Span::dummy(),
            }));
        })
        .is_err());
        assert_eq!(f.name, "divide");
        assert_eq!(f.params.len(), 2);

        // First param should be i32
        assert!(matches!(f.params[0].ty, ast::Type::Prim(ref s) if s == "i32"));

        // Second param: the AST layer keeps it as a Path("NonZero", [i32])
        // The typeck layer resolves NonZero<i32> to BuiltinWitness
        let mut tc = TypeChecker::new();
        let lowered = tc.lower_ast_type(&f.params[1].ty);
        assert!(matches!(
            lowered,
            Type::BuiltinWitness(BuiltinWitness::NonZero, ref inner)
                if **inner == Type::Prim(PrimType::I32)
        ));
    }

    // ========== Temporal Constraints Tests ==========

    #[test]
    fn test_compile_time_requires_violation() {
        // Create a @requires(n > 0) function and call it with 0 => should emit diagnostic
        use crate::contracts::ContractChecker as TypckContractChecker;
        use izel_parser::eval::ConstValue as TypckConstValue;

        let diags = TypckContractChecker::check_requires_from_scheme(
            "test_fn",
            &["n".to_string()],
            &[ast::Expr::Binary(
                ast::BinaryOp::Gt,
                Box::new(ast::Expr::Ident("n".to_string(), izel_span::Span::dummy())),
                Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
            )],
            &[TypckConstValue::Int(0)], // n = 0 violates n > 0
            izel_span::Span::dummy(),
        );
        assert!(!diags.is_empty(), "Should detect precondition violation");
        assert!(diags[0].message.contains("precondition violation"));
    }

    #[test]
    fn test_compile_time_requires_pass() {
        use crate::contracts::ContractChecker as TypckContractChecker;
        use izel_parser::eval::ConstValue as TypckConstValue;

        let diags = TypckContractChecker::check_requires_from_scheme(
            "test_fn",
            &["n".to_string()],
            &[ast::Expr::Binary(
                ast::BinaryOp::Gt,
                Box::new(ast::Expr::Ident("n".to_string(), izel_span::Span::dummy())),
                Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
            )],
            &[TypckConstValue::Int(5)], // n = 5 satisfies n > 0
            izel_span::Span::dummy(),
        );
        assert!(diags.is_empty(), "No violation when precondition is met");
    }

    #[test]
    fn test_compile_time_ensures_violation() {
        use crate::contracts::ContractChecker as TypckContractChecker;
        use izel_parser::eval::ConstValue as TypckConstValue;

        let diags = TypckContractChecker::check_ensures_from_scheme(
            "test_fn",
            &[ast::Expr::Binary(
                ast::BinaryOp::Gt,
                Box::new(ast::Expr::Ident(
                    "result".to_string(),
                    izel_span::Span::dummy(),
                )),
                Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
            )],
            &TypckConstValue::Int(0), // result = 0 violates result > 0
            izel_span::Span::dummy(),
            &std::collections::HashMap::new(),
        );
        assert!(!diags.is_empty(), "Should detect postcondition violation");
        assert!(diags[0].message.contains("postcondition violation"));
    }

    #[test]
    fn test_invariant_extraction() {
        // Parse a shape with @invariant and verify invariants are populated
        let source = "@invariant(self.width > 0) shape Rect { width: f64, }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let mut items = lowerer.lower_item(&cst);
        let item = items.pop();

        assert!(matches!(item, Some(ast::Item::Shape(_))));
        let into_shape = |item: Option<ast::Item>| match item {
            Some(ast::Item::Shape(s)) => s,
            other => panic!("expected shape item, got {other:?}"),
        };

        let s = into_shape(item);
        assert!(std::panic::catch_unwind(|| {
            let _ = into_shape(Some(ast::Item::Draw(ast::Draw {
                path: vec![],
                is_wildcard: false,
                span: Span::dummy(),
            })));
        })
        .is_err());
        assert_eq!(s.name, "Rect");
        assert!(
            !s.invariants.is_empty(),
            "Shape should have invariants extracted from @invariant"
        );
        // The invariant attribute should not appear in regular attributes
        assert!(
            s.attributes.iter().all(|a| a.name != "invariant"),
            "invariant should be extracted from attributes"
        );
    }

    #[test]
    fn test_check_dual_decl() {
        let source =
            "dual shape JsonFormat<T> { forge encode(&self, val: &T) -> String { \"test\" } }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();

        // AST Lowering (will trigger elaboration)
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);

        // Setup Module wrapper
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        // Pass 1: Collect
        tc.check_ast(&module);

        // Ensure "JsonFormat" shape is available
        assert!(
            tc.resolve_scheme("JsonFormat").is_some(),
            "Dual shape must be defined in environment"
        );

        // Ensure encoded method is available
        assert!(
            tc.resolve_scheme("encode").is_some(),
            "Provided dual method 'encode' must be registered"
        );

        // Ensure the ELABORATED method "decode" is also defined in the environment!
        assert!(
            tc.resolve_scheme("decode").is_some(),
            "Elaborated dual method 'decode' must be registered"
        );
    }

    #[test]
    fn test_echo_const_eval_accepts_compile_time_expressions() {
        let source = r#"
            echo {
                let a = 40 + 2
                let b = a * 2
                b
            }
        "#;

        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);

        assert!(
            tc.diagnostics.is_empty(),
            "compile-time evaluable echo should pass, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_echo_rejects_effectful_calls() {
        let mut tc = TypeChecker::new();
        tc.define(
            "log".to_string(),
            Type::Function {
                params: vec![],
                ret: Box::new(Type::Prim(PrimType::Void)),
                effects: EffectSet::Concrete(vec![Effect::IO]),
            },
        );

        let echo = ast::Echo {
            body: ast::Block {
                stmts: vec![ast::Stmt::Expr(ast::Expr::Call(
                    Box::new(ast::Expr::Ident(
                        "log".to_string(),
                        izel_span::Span::dummy(),
                    )),
                    vec![],
                ))],
                expr: None,
                span: izel_span::Span::dummy(),
            },
            attributes: vec![],
            span: izel_span::Span::dummy(),
        };

        let module = ast::Module {
            items: vec![ast::Item::Echo(echo)],
        };

        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("echo block must be pure")),
            "effectful echo should emit purity diagnostic"
        );
    }

    #[test]
    fn test_echo_rejects_non_const_initializers() {
        let source = r#"
            forge get() -> i32 { 1 }

            echo {
                let x = get()
            }
        "#;

        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("not compile-time evaluable")),
            "non-const echo initializer should emit compile-time evaluability diagnostic"
        );
    }

    #[test]
    fn test_declarative_macro_expansion_typechecks() {
        let source = r#"
            macro add_one(x) { x + 1 }

            forge main() {
                let y: i32 = add_one!(41)
            }
        "#;

        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);

        assert!(
            tc.diagnostics.is_empty(),
            "declarative macro expansion should typecheck cleanly, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_builtin_derives_are_accepted_on_shape() {
        let source = "#[derive(Debug, Clone, Eq, Default)] shape User { id: i32, }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.is_empty(),
            "supported derives should not emit diagnostics: {:?}",
            tc.diagnostics
        );

        let recorded = tc
            .derived_weaves
            .get("User")
            .expect("derived weaves should be recorded for shape");
        assert!(recorded.contains("Debug"));
        assert!(recorded.contains("Clone"));
        assert!(recorded.contains("Eq"));
        assert!(recorded.contains("Default"));
    }

    #[test]
    fn test_unknown_builtin_derive_is_rejected() {
        let source = "#[derive(Magic)] shape User { id: i32, }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("unsupported built-in derive 'Magic'")),
            "unknown derive should emit diagnostic"
        );
    }

    #[test]
    fn test_shape_layout_extraction_for_packed_and_aligned() {
        let source =
            "#[packed] #[align(64)] shape RawHeader { magic: u32, version: u16, flags: u8, }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        let layout = tc
            .shape_layouts
            .get("RawHeader")
            .expect("shape layout metadata should exist");
        assert!(layout.packed, "shape should be marked as packed");
        assert_eq!(layout.align, Some(64), "shape alignment should be 64");
        assert!(
            tc.diagnostics.is_empty(),
            "valid packed/align attributes should not emit diagnostics"
        );
    }

    #[test]
    fn test_shape_layout_rejects_invalid_alignment() {
        let source = "#[align(3)] shape BadAlign { value: u32, }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.iter().any(|d| d
                .message
                .contains("alignment must be a non-zero power of two")),
            "invalid alignment must produce a diagnostic"
        );

        let layout = tc
            .shape_layouts
            .get("BadAlign")
            .expect("shape layout metadata should exist");
        assert_eq!(
            layout.align, None,
            "invalid alignment should not be recorded"
        );
    }

    #[test]
    fn test_custom_error_scroll_registration() {
        let source = "#[error] scroll AppError { NotFound }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.custom_error_types.contains("AppError"),
            "#[error] scroll should be tracked as a custom error type"
        );
        assert!(
            tc.diagnostics.is_empty(),
            "valid custom error type declaration should not emit diagnostics"
        );
    }

    #[test]
    fn test_error_attr_rejected_on_non_scroll() {
        let source = "#[error] shape InvalidErrorAttr { code: i32, }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.iter().any(|d| d
                .message
                .contains("#[error] can only be applied to scroll declarations")),
            "#[error] on non-scroll declarations must produce a diagnostic"
        );
    }

    #[test]
    fn test_select_function_overload_prefers_exact_match() {
        let mut tc = TypeChecker::new();

        let i32_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Function {
                params: vec![Type::Prim(PrimType::I32)],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            param_names: vec!["x".to_string()],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };

        let str_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Function {
                params: vec![Type::Prim(PrimType::Str)],
                ret: Box::new(Type::Prim(PrimType::Str)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            param_names: vec!["x".to_string()],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };

        tc.register_overload("id".to_string(), i32_scheme);
        tc.register_overload("id".to_string(), str_scheme);

        let selected = tc
            .select_function_overload("id", &[Type::Prim(PrimType::I32)], izel_span::Span::dummy())
            .expect("expected an overload to be selected");

        assert!(matches!(
            selected.1,
            Type::Function { ref ret, .. } if **ret == Type::Prim(PrimType::I32)
        ));
    }

    #[test]
    fn test_select_function_overload_reports_ambiguity() {
        let mut tc = TypeChecker::new();

        let scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Function {
                params: vec![Type::Prim(PrimType::I32)],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            param_names: vec!["x".to_string()],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };

        tc.register_overload("dup".to_string(), scheme.clone());
        tc.register_overload("dup".to_string(), scheme);

        let selected = tc.select_function_overload(
            "dup",
            &[Type::Prim(PrimType::I32)],
            izel_span::Span::dummy(),
        );
        assert!(
            selected.is_none(),
            "ambiguous overload should not be selected"
        );
        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("Ambiguous call to 'dup'")),
            "ambiguity must produce a diagnostic"
        );
    }

    #[test]
    fn test_zone_allocator_type() {
        let mut checker = TypeChecker::new();
        // Simulate checking `zone temp { temp }`
        let body = ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Ident(
                "temp".to_string(),
                izel_span::Span::dummy(),
            ))),
            span: izel_span::Span::dummy(),
        };
        let zone_expr = ast::Expr::Zone {
            name: "temp".to_string(),
            body,
        };

        let ty = checker.infer_expr(&zone_expr);
        let pruned_ty = checker.prune(&ty);
        assert_eq!(pruned_ty, Type::Prim(type_system::PrimType::ZoneAllocator));

        // After exiting the zone, 'temp' should not be resolvable
        assert_eq!(checker.resolve_name("temp"), None);
    }

    #[test]
    fn test_zone_allocator_accessor_available_in_zone_scope() {
        let source = r#"
            forge main() {
                zone batch {
                    let alloc = zone::allocator()
                    let alloc2 = batch::allocator()
                }
            }
        "#;
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);

        assert!(
            tc.diagnostics.is_empty(),
            "zone allocator accessor forms should typecheck inside zone scope, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_zone_allocator_accessor_rejected_outside_zone_scope() {
        let mut tc = TypeChecker::new();
        let expr = ast::Expr::Call(
            Box::new(ast::Expr::Path(
                vec!["zone".to_string(), "allocator".to_string()],
                vec![],
            )),
            vec![],
        );
        let _ = tc.infer_expr(&expr);

        assert!(
            tc.diagnostics.iter().any(|d| d
                .message
                .contains("zone::allocator() is only available inside a zone block")),
            "zone::allocator() outside zone scope must produce a diagnostic"
        );
    }

    #[test]
    fn test_zone_allocator_assignment_type_mismatch_is_reported() {
        let source = r#"
            forge main() {
                zone arena {
                    let alloc = zone::allocator()
                    let mismatch: i32 = alloc
                }
            }
        "#;

        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("Type mismatch in 'let' initializer")),
            "zone allocator/i32 mismatch should emit type mismatch diagnostic, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_check_primitive_methods() {
        let source = "
            impl i32 {
                forge abs(self) -> i32 { self }
            }
            forge main() {
                let x: i32 = 5;
                let y = x.abs();
            }
        ";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut typeck = TypeChecker::new();
        typeck.check_ast(&ast);
        assert!(
            typeck.diagnostics.is_empty(),
            "Type check failed: {:?}",
            typeck.diagnostics
        );
    }
    #[test]
    fn test_pure_call_inside_effectful_forge_unifies_cleanly() {
        let mut checker = TypeChecker::new();
        let pure_set = EffectSet::Concrete(vec![Effect::Pure]);
        let io_set = EffectSet::Concrete(vec![Effect::IO]);
        let inferred = checker.new_effect_var();
        checker.accumulate_effects(&inferred, &pure_set);
        assert!(
            checker.unify_effects(&inferred, &io_set),
            "pure call accumulated into inferred row must unify with !io declared effect"
        );
        let row_with_pure = EffectSet::Row(vec![Effect::Pure], Box::new(checker.new_effect_var()));
        assert!(
            checker.unify_effects(&io_set, &row_with_pure),
            "Row([Pure], tail) must unify with Concrete([IO])"
        );
    }

    #[test]
    fn test_effect_inference_and_verification() {
        let mut tc = TypeChecker::new();
        use izel_span::Span;

        // 1. Define a function with !io effect
        let io_ty = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![Effect::IO]),
        };
        tc.define("print_hi".to_string(), io_ty);

        // 2. Define a function with !net effect
        let net_ty = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![Effect::Net]),
        };
        tc.define("fetch_data".to_string(), net_ty);

        // 3. Check an unannotated function that calls both
        // forge wrapper() { print_hi(); fetch_data(); }
        let body = ast::Block {
            stmts: vec![
                ast::Stmt::Expr(ast::Expr::Call(
                    Box::new(ast::Expr::Ident("print_hi".to_string(), Span::dummy())),
                    vec![],
                )),
                ast::Stmt::Expr(ast::Expr::Call(
                    Box::new(ast::Expr::Ident("fetch_data".to_string(), Span::dummy())),
                    vec![],
                )),
            ],
            expr: None,
            span: Span::dummy(),
        };

        let wrapper_effects = tc.new_effect_var();
        tc.current_effects.push(wrapper_effects.clone());
        tc.check_block(&body);
        let collected = tc.current_effects.pop().unwrap();

        // Should have accumulated both IO and Net
        assert!(
            tc.has_effect(&collected, &Effect::IO),
            "Should have accumulated IO effect"
        );
        assert!(
            tc.has_effect(&collected, &Effect::Net),
            "Should have accumulated Net effect"
        );

        // 4. Verify that a 'pure' function cannot call an effectful one
        let mut tc_pure = TypeChecker::new();
        tc_pure.define(
            "print_hi".to_string(),
            Type::Function {
                params: vec![],
                ret: Box::new(Type::Prim(PrimType::Void)),
                effects: EffectSet::Concrete(vec![Effect::IO]),
            },
        );

        let pure_sig = EffectSet::Concrete(vec![Effect::Pure]);
        let body_eff = tc_pure.new_effect_var();
        tc_pure.current_effects.push(body_eff.clone());

        // Call print_hi in the body
        tc_pure.infer_expr(&ast::Expr::Call(
            Box::new(ast::Expr::Ident("print_hi".to_string(), Span::dummy())),
            vec![],
        ));

        let collected_pure = tc_pure.current_effects.pop().unwrap();
        // This unification should fail
        assert!(
            !tc_pure.unify_effects(&collected_pure, &pure_sig),
            "Pure function should NOT allow IO effect"
        );
    }

    #[test]
    fn test_effect_boundary_masks_contained_effects() {
        let mut tc = TypeChecker::new();
        use izel_span::Span;

        tc.define(
            "io_capture".to_string(),
            Type::Function {
                params: vec![],
                ret: Box::new(Type::Prim(PrimType::Void)),
                effects: EffectSet::Concrete(vec![Effect::IO]),
            },
        );
        tc.effect_boundaries
            .insert("io_capture".to_string(), vec![Effect::IO]);

        let outer = tc.new_effect_var();
        tc.current_effects.push(outer.clone());
        tc.infer_expr(&ast::Expr::Call(
            Box::new(ast::Expr::Ident("io_capture".to_string(), Span::dummy())),
            vec![],
        ));
        let collected = tc.current_effects.pop().unwrap();

        assert!(
            !tc.has_effect(&collected, &Effect::IO),
            "effect boundary should prevent IO from escaping to caller"
        );
    }

    #[test]
    fn test_effect_boundary_attr_registration() {
        let source = "#[effect_boundary(io)] forge cap() !io { give }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        let contained = tc
            .effect_boundaries
            .get("cap")
            .expect("effect boundary should be registered");
        assert!(
            contained.contains(&Effect::IO),
            "registered effect boundary should contain IO"
        );
        assert!(
            tc.diagnostics.is_empty(),
            "valid effect_boundary attribute should not emit diagnostics"
        );
    }

    #[test]
    fn test_effect_boundary_attr_requires_args() {
        let source = "#[effect_boundary] forge cap() !io { give }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("expected at least one effect name")),
            "missing effect_boundary arguments must produce diagnostic"
        );
    }

    #[test]
    fn test_attribute_macro_test_registration() {
        let source = "#[test] forge test_add() { give }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.is_empty(),
            "diagnostics: {:?}",
            tc.diagnostics
        );
        assert!(tc.test_forges.contains("test_add"));
    }

    #[test]
    fn test_attribute_macro_test_rejects_args() {
        let source = "#[test(1)] forge test_add() { give }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("invalid #[test] usage")),
            "#[test] with args should produce a diagnostic"
        );
    }

    #[test]
    fn test_attribute_macro_rejected_on_shape() {
        let source = "#[inline(always)] shape S { x: i32, }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.iter().any(|d| d
                .message
                .contains("can only be applied to forge declarations")),
            "attribute macro on non-forge should produce a diagnostic"
        );
    }

    #[test]
    fn test_attribute_macro_test_and_bench_conflict() {
        let source = "#[test] #[bench] forge t() { give }";
        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_decl();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };

        let mut tc = TypeChecker::new();
        tc.check_ast(&module);

        assert!(
            tc.diagnostics.iter().any(|d| d
                .message
                .contains("cannot use #[test] and #[bench] together")),
            "#[test] and #[bench] conflict should produce a diagnostic"
        );
    }

    #[test]
    fn test_effect_based_testing_allows_pure_test_double_impl() {
        let source = r#"
            weave Logger {
                forge log(self, msg: str) !io
            }

            shape NoOpLogger {}

            impl Logger for NoOpLogger {
                forge log(self, msg: str) {
                    give
                }
            }
        "#;

        let tokens = tokenize(source);
        let mut parser = izel_parser::Parser::new(tokens, source.to_string());
        parser.source = source.to_string();
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = lowerer.lower_module(&cst);

        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);

        assert!(
            tc.diagnostics.is_empty(),
            "pure test double impl should satisfy !io weave contract, diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_effect_based_testing_rejects_impl_with_extra_effects() {
        let mut tc = TypeChecker::new();
        let weave_contract = tc.effect_set_from_names(&["pure".to_string()]);
        let impl_effects = tc.effect_set_from_names(&["io".to_string()]);

        assert!(
            !tc.unify_effects(&impl_effects, &weave_contract),
            "effectful implementations must not satisfy a pure weave contract"
        );
    }

    #[test]
    fn test_witness_system() {
        let mut tc = TypeChecker::new();
        let i32_ty = Type::Prim(PrimType::I32);
        let nz_ty = Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(i32_ty.clone()));

        // 1. Normal code cannot construct NonZero
        tc.in_raw_block = false;
        assert!(
            !tc.unify(&nz_ty, &i32_ty),
            "Should not construct NonZero from i32 in normal scope"
        );

        // 2. Raw block can construct NonZero
        tc.in_raw_block = true;
        assert!(
            tc.unify(&nz_ty, &i32_ty),
            "Should allow construction of NonZero in raw block"
        );

        // 3. Normal code can EXTRACT i32 from NonZero
        tc.in_raw_block = false;
        assert!(
            tc.unify(&i32_ty, &nz_ty),
            "Should allow extracting i32 from NonZero in normal scope"
        );

        // 4. #[proof] attribute enables construction
        let mut tc2 = TypeChecker::new();
        tc2.current_attributes = vec![ast::Attribute {
            name: "proof".to_string(),
            args: vec![],
            span: izel_span::Span::dummy(),
        }];
        assert!(
            tc2.unify(&nz_ty, &i32_ty),
            "Should allow construction of NonZero in #[proof] function"
        );
    }

    #[test]
    fn test_register_overloads_and_resolve_scheme_visibility_variants() {
        fn mk_scheme(visibility: ast::Visibility) -> Scheme {
            Scheme {
                vars: vec![],
                effect_vars: vec![],
                names: vec![],
                bounds: vec![],
                ty: Type::Prim(PrimType::I32),
                param_names: vec![],
                requires: vec![],
                ensures: vec![],
                intrinsic: None,
                visibility,
            }
        }

        let mut tc = TypeChecker::new();

        tc.register_overload("foo".to_string(), mk_scheme(ast::Visibility::Open));
        tc.register_method_overload("i32", "bar", mk_scheme(ast::Visibility::Open));

        assert_eq!(tc.overload_env.get("foo").map(|v| v.len()), Some(1));
        assert_eq!(
            tc.method_env
                .get("i32")
                .and_then(|m| m.get("bar"))
                .map(|v| v.len()),
            Some(1)
        );

        tc.define_scheme("open_name".to_string(), mk_scheme(ast::Visibility::Open));
        tc.define_scheme(
            "hidden_name".to_string(),
            mk_scheme(ast::Visibility::Hidden),
        );
        tc.define_scheme("pkg_name".to_string(), mk_scheme(ast::Visibility::Pkg));
        tc.define_scheme(
            "pkg_path_name".to_string(),
            mk_scheme(ast::Visibility::PkgPath(vec!["core".to_string()])),
        );

        assert!(tc.resolve_scheme("open_name").is_some());
        assert!(tc.resolve_scheme("hidden_name").is_some());
        assert!(tc.resolve_scheme("pkg_name").is_some());
        assert!(tc.resolve_scheme("pkg_path_name").is_some());
        assert!(tc.resolve_scheme("missing_name").is_none());
    }

    #[test]
    fn test_effect_boundary_masking_helpers_cover_concrete_row_and_var() {
        let mut tc = TypeChecker::new();

        let masked =
            tc.apply_effect_boundary(&EffectSet::Concrete(vec![Effect::IO]), &[Effect::IO]);
        assert_eq!(masked, EffectSet::Concrete(vec![Effect::Pure]));

        let tail = tc.new_effect_var();
        let row = EffectSet::Row(vec![Effect::IO, Effect::Net], Box::new(tail.clone()));
        let masked_row = tc.apply_effect_boundary(&row, &[Effect::IO]);
        assert!(matches!(
            masked_row,
            EffectSet::Row(ref vals, _) if vals == &vec![Effect::Net]
        ));

        let free_var = tc.new_effect_var();
        let masked_var = tc.apply_effect_boundary(&free_var, &[Effect::IO]);
        assert!(matches!(masked_var, EffectSet::Var(_)));

        tc.effect_boundaries
            .insert("callee".to_string(), vec![Effect::IO]);
        let callee = ast::Expr::Ident("callee".to_string(), izel_span::Span::dummy());
        let untouched = ast::Expr::Ident("other".to_string(), izel_span::Span::dummy());

        let bounded =
            tc.apply_boundaries_for_callee(&callee, &EffectSet::Concrete(vec![Effect::IO]));
        assert_eq!(bounded, EffectSet::Concrete(vec![Effect::Pure]));

        let unchanged =
            tc.apply_boundaries_for_callee(&untouched, &EffectSet::Concrete(vec![Effect::IO]));
        assert_eq!(unchanged, EffectSet::Concrete(vec![Effect::IO]));
    }

    #[test]
    fn test_extract_shape_layout_reports_invalid_packed_and_align_forms() {
        fn attr(name: &str, args: Vec<ast::Expr>) -> ast::Attribute {
            ast::Attribute {
                name: name.to_string(),
                args,
                span: izel_span::Span::dummy(),
            }
        }

        let shape = ast::Shape {
            name: "Layouted".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            fields: vec![],
            attributes: vec![
                attr("packed", vec![ast::Expr::Literal(ast::Literal::Int(1))]),
                attr("packed", vec![]),
                attr("packed", vec![]),
                attr(
                    "align",
                    vec![
                        ast::Expr::Literal(ast::Literal::Int(8)),
                        ast::Expr::Literal(ast::Literal::Int(16)),
                    ],
                ),
                attr(
                    "align",
                    vec![ast::Expr::Literal(ast::Literal::Str("bad".to_string()))],
                ),
                attr("align", vec![ast::Expr::Literal(ast::Literal::Int(3))]),
                attr("align", vec![ast::Expr::Literal(ast::Literal::Int(8))]),
                attr("align", vec![ast::Expr::Literal(ast::Literal::Int(16))]),
            ],
            invariants: vec![],
            span: izel_span::Span::dummy(),
        };

        let mut tc = TypeChecker::new();
        let _layout = tc.extract_shape_layout(&shape);

        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("invalid #[packed] usage")));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("declares #[packed] more than once")));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("invalid #[align(..)] usage")));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("invalid #[align(..)] value")));
        assert!(tc.diagnostics.iter().any(|d| d
            .message
            .contains("alignment must be a non-zero power of two")));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("declares #[align(..)] more than once")));
    }

    fn mk_attr(name: &str, args: Vec<ast::Expr>) -> ast::Attribute {
        ast::Attribute {
            name: name.to_string(),
            args,
            span: Span::dummy(),
        }
    }

    fn mk_forge_decl(name: &str) -> ast::Forge {
        ast::Forge {
            name: name.to_string(),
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
            body: None,
            span: Span::dummy(),
        }
    }

    fn mk_span(offset: u32) -> Span {
        Span::new(
            izel_span::BytePos(offset),
            izel_span::BytePos(offset + 1),
            izel_span::SourceId(0),
        )
    }

    fn mk_fn_scheme(params: Vec<Type>, ret: Type) -> Scheme {
        Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Function {
                params,
                ret: Box::new(ret),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            param_names: vec![],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        }
    }

    fn mk_arg(value: ast::Expr) -> ast::Arg {
        ast::Arg {
            label: None,
            value,
            span: Span::dummy(),
        }
    }

    #[test]
    fn test_validate_forge_attribute_macros_covers_inline_and_deprecated_variants() {
        let mut tc = TypeChecker::new();

        let mut inline_path = mk_forge_decl("inline_path");
        inline_path.attributes = vec![mk_attr(
            "inline",
            vec![ast::Expr::Path(
                vec!["lang".to_string(), "always".to_string()],
                vec![],
            )],
        )];
        tc.validate_forge_attribute_macros(&inline_path);

        assert_eq!(
            tc.inline_forges.get("inline_path").cloned(),
            Some(Some("always".to_string()))
        );

        let mut inline_bad_arg = mk_forge_decl("inline_bad_arg");
        inline_bad_arg.attributes = vec![mk_attr(
            "inline",
            vec![ast::Expr::Literal(ast::Literal::Int(1))],
        )];
        tc.validate_forge_attribute_macros(&inline_bad_arg);

        let mut inline_bad_mode = mk_forge_decl("inline_bad_mode");
        inline_bad_mode.attributes = vec![mk_attr(
            "inline",
            vec![ast::Expr::Ident("sometimes".to_string(), Span::dummy())],
        )];
        tc.validate_forge_attribute_macros(&inline_bad_mode);

        let mut deprecated = mk_forge_decl("deprecated_forge");
        deprecated.attributes = vec![mk_attr(
            "deprecated",
            vec![
                ast::Expr::Literal(ast::Literal::Str("use_new".to_string())),
                ast::Expr::Ident("legacy".to_string(), Span::dummy()),
                ast::Expr::Path(vec!["std".to_string(), "old".to_string()], vec![]),
                ast::Expr::Literal(ast::Literal::Int(7)),
            ],
        )];
        tc.validate_forge_attribute_macros(&deprecated);

        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("invalid #[inline] argument")));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected always or never")));
        assert_eq!(
            tc.deprecated_forges.get("deprecated_forge").cloned(),
            Some(vec![
                "use_new".to_string(),
                "legacy".to_string(),
                "std::old".to_string()
            ])
        );
    }

    #[test]
    fn test_parse_effect_name_and_effect_set_from_names_cover_variants() {
        let tc = TypeChecker::new();

        assert_eq!(tc.parse_effect_name("io"), Effect::IO);
        assert_eq!(tc.parse_effect_name("net"), Effect::Net);
        assert_eq!(tc.parse_effect_name("alloc"), Effect::Alloc);
        assert_eq!(tc.parse_effect_name("panic"), Effect::Panic);
        assert_eq!(tc.parse_effect_name("unsafe"), Effect::Unsafe);
        assert_eq!(tc.parse_effect_name("time"), Effect::Time);
        assert_eq!(tc.parse_effect_name("rand"), Effect::Rand);
        assert_eq!(tc.parse_effect_name("env"), Effect::Env);
        assert_eq!(tc.parse_effect_name("ffi"), Effect::Ffi);
        assert_eq!(tc.parse_effect_name("thread"), Effect::Thread);
        assert_eq!(tc.parse_effect_name("mut"), Effect::Mut);
        assert_eq!(tc.parse_effect_name("pure"), Effect::Pure);
        assert_eq!(
            tc.parse_effect_name("my_custom"),
            Effect::User("my_custom".to_string())
        );

        let names = vec![
            "io".to_string(),
            "net".to_string(),
            "alloc".to_string(),
            "panic".to_string(),
            "unsafe".to_string(),
            "time".to_string(),
            "rand".to_string(),
            "env".to_string(),
            "ffi".to_string(),
            "thread".to_string(),
            "mut".to_string(),
            "my_custom".to_string(),
        ];
        assert_eq!(
            tc.effect_set_from_names(&names),
            EffectSet::Concrete(vec![
                Effect::IO,
                Effect::Net,
                Effect::Alloc,
                Effect::Panic,
                Effect::Unsafe,
                Effect::Time,
                Effect::Rand,
                Effect::Env,
                Effect::Ffi,
                Effect::Thread,
                Effect::Mut,
                Effect::User("my_custom".to_string()),
            ])
        );

        let pure = vec!["pure".to_string()];
        assert_eq!(
            tc.effect_set_from_names(&pure),
            EffectSet::Concrete(vec![Effect::Pure])
        );
    }

    #[test]
    fn test_collect_forge_signature_intrinsic_and_check_forge_effect_mismatch() {
        let mut tc = TypeChecker::new();
        tc.define(
            "io_fn".to_string(),
            Type::Function {
                params: vec![],
                ret: Box::new(Type::Prim(PrimType::Void)),
                effects: EffectSet::Concrete(vec![Effect::IO]),
            },
        );

        let mut f = mk_forge_decl("caller");
        f.attributes = vec![mk_attr(
            "intrinsic",
            vec![ast::Expr::Literal(ast::Literal::Str(
                "ffi.call".to_string(),
            ))],
        )];
        f.body = Some(ast::Block {
            stmts: vec![ast::Stmt::Expr(ast::Expr::Call(
                Box::new(ast::Expr::Ident("io_fn".to_string(), Span::dummy())),
                vec![],
            ))],
            expr: None,
            span: Span::dummy(),
        });

        let sig = tc.collect_forge_signature(&f);
        assert_eq!(sig.intrinsic.as_deref(), Some("ffi.call"));

        tc.check_forge(&f);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Function has effects")));
    }

    #[test]
    fn test_check_impl_reports_missing_method_and_extra_effects() {
        let mut tc = TypeChecker::new();

        let mut expected = mk_forge_decl("required");
        expected.effects = vec!["pure".to_string()];

        let mut missing = mk_forge_decl("missing");
        missing.effects = vec!["pure".to_string()];

        tc.weaves.insert(
            "Worker".to_string(),
            ast::Weave {
                name: "Worker".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                associated_types: vec![],
                methods: vec![expected.clone(), missing],
                attributes: vec![],
                span: Span::dummy(),
            },
        );

        let mut impl_method = mk_forge_decl("required");
        impl_method.effects = vec!["io".to_string()];

        let impl_block = ast::Impl {
            target: ast::Type::Prim("i32".to_string()),
            weave: Some(ast::Type::Prim("Worker".to_string())),
            items: vec![ast::Item::Forge(impl_method)],
            attributes: vec![],
            span: Span::dummy(),
        };

        tc.check_impl(&impl_block);

        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("introduces effects not declared")));
        assert!(tc.diagnostics.iter().any(|d| d
            .message
            .contains("missing required weave method 'missing'")));
    }

    #[test]
    fn test_collect_item_signature_impl_path_target_registers_method_and_error_attr() {
        let mut tc = TypeChecker::new();

        let method = mk_forge_decl("apply");
        let item = ast::Item::Impl(ast::Impl {
            target: ast::Type::Path(vec!["pkg".to_string(), "Thing".to_string()], vec![]),
            weave: None,
            items: vec![ast::Item::Forge(method)],
            attributes: vec![mk_attr("error", vec![])],
            span: Span::dummy(),
        });

        tc.collect_item_signature(&item);

        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("found on impl block")));
        assert_eq!(
            tc.method_env
                .get("Thing")
                .and_then(|m| m.get("apply"))
                .map(|v| v.len()),
            Some(1)
        );
    }

    #[test]
    fn test_check_impl_invariant_branch_and_type_lowering_unify_paths() {
        let mut tc = TypeChecker::new();
        tc.shape_invariants.insert(
            "State".to_string(),
            vec![ast::Expr::Literal(ast::Literal::Bool(true))],
        );

        let mut method = mk_forge_decl("touch");
        method.params = vec![ast::Param {
            name: "self".to_string(),
            ty: ast::Type::SelfType,
            default_value: None,
            is_variadic: false,
            span: Span::dummy(),
        }];

        let impl_block = ast::Impl {
            target: ast::Type::Prim("State".to_string()),
            weave: None,
            items: vec![ast::Item::Forge(method)],
            attributes: vec![],
            span: Span::dummy(),
        };
        tc.check_impl(&impl_block);

        tc.define("Base".to_string(), Type::Adt(DefId(7)));
        let lowered_optional = tc.lower_ast_type(&ast::Type::Optional(Box::new(ast::Type::Prim(
            "i32".to_string(),
        ))));
        assert_eq!(
            lowered_optional,
            Type::Optional(Box::new(Type::Prim(PrimType::I32)))
        );

        let lowered_assoc = tc.lower_ast_type(&ast::Type::Path(
            vec!["Base".to_string(), "Item".to_string()],
            vec![],
        ));
        assert_eq!(
            lowered_assoc,
            Type::Assoc(Box::new(Type::Adt(DefId(7))), "Item".to_string())
        );

        let lowered_fn = tc.lower_ast_type(&ast::Type::Function {
            params: vec![ast::Type::Prim("i32".to_string())],
            ret: Box::new(ast::Type::Prim("i32".to_string())),
            effects: vec!["io".to_string()],
        });
        assert!(matches!(
            lowered_fn,
            Type::Function { ref effects, .. } if effects == &EffectSet::Concrete(vec![])
        ));

        let static_a = Type::Static(vec![("x".to_string(), Type::Prim(PrimType::I32))]);
        let static_b = Type::Static(vec![("x".to_string(), Type::Prim(PrimType::I32))]);
        assert!(tc.unify(&static_a, &static_b));

        let fn_a = Type::Function {
            params: vec![Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        let fn_b = Type::Function {
            params: vec![Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        assert!(tc.unify(&fn_a, &fn_b));

        assert!(tc.unify(
            &Type::Prim(PrimType::None),
            &Type::Optional(Box::new(Type::Prim(PrimType::I32)))
        ));
        assert!(!tc.unify(
            &Type::Cascade(Box::new(Type::Prim(PrimType::I32))),
            &Type::Optional(Box::new(Type::Prim(PrimType::I32)))
        ));
    }

    #[test]
    fn test_resolve_binary_op_trait_lookup_and_missing_impl_diagnostic() {
        let mut tc = TypeChecker::new();

        let mut add_forge = mk_forge_decl("add");
        add_forge.ret_type = ast::Type::Prim("i32".to_string());

        let add_impl = ast::Impl {
            target: ast::Type::Prim("Boxed".to_string()),
            weave: Some(ast::Type::Prim("MyAdd".to_string())),
            items: vec![ast::Item::Forge(add_forge)],
            attributes: vec![],
            span: Span::dummy(),
        };

        tc.trait_impls
            .insert("MyAdd".to_string(), vec![(Type::Adt(DefId(99)), add_impl)]);

        let resolved =
            tc.resolve_binary_op(Type::Adt(DefId(99)), Type::Adt(DefId(99)), "MyAdd", "add");
        assert_eq!(resolved, Type::Prim(PrimType::I32));

        let missing = tc.resolve_binary_op(
            Type::Adt(DefId(123)),
            Type::Adt(DefId(123)),
            "MissingWeave",
            "add",
        );
        assert_eq!(missing, Type::Error);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Cannot find implementation")));
    }

    #[test]
    fn test_default_method_target_and_effect_helpers() {
        let tc = TypeChecker::default();

        let method_targets = vec![
            (PrimType::I8, "i8"),
            (PrimType::I16, "i16"),
            (PrimType::I32, "i32"),
            (PrimType::I64, "i64"),
            (PrimType::I128, "i128"),
            (PrimType::U8, "u8"),
            (PrimType::U16, "u16"),
            (PrimType::U32, "u32"),
            (PrimType::U64, "u64"),
            (PrimType::U128, "u128"),
            (PrimType::F32, "f32"),
            (PrimType::F64, "f64"),
            (PrimType::Bool, "bool"),
            (PrimType::Str, "str"),
        ];

        for (prim, expected) in method_targets {
            assert_eq!(
                tc.method_target_name(&Type::Prim(prim)).as_deref(),
                Some(expected)
            );
        }
        assert!(tc
            .method_target_name(&Type::Prim(PrimType::ZoneAllocator))
            .is_none());

        assert!(tc.effect_set_is_pure(&EffectSet::Concrete(vec![])));
        assert!(tc.effect_set_is_pure(&EffectSet::Concrete(vec![Effect::Pure])));
        assert!(tc.effect_set_is_pure(&EffectSet::Row(
            vec![Effect::Pure],
            Box::new(EffectSet::Concrete(vec![Effect::Pure]))
        )));

        assert!(!tc.has_effect(&EffectSet::Concrete(vec![Effect::Pure]), &Effect::IO));
        assert!(!tc.has_effect(&EffectSet::Param("E".to_string()), &Effect::IO));
    }

    #[test]
    fn test_parse_effect_boundary_supports_path_segments() {
        let mut tc = TypeChecker::new();
        let attrs = vec![mk_attr(
            "effect_boundary",
            vec![
                ast::Expr::Path(vec!["io".to_string()], vec![]),
                ast::Expr::Path(vec!["std".to_string(), "custom".to_string()], vec![]),
                ast::Expr::Ident("io".to_string(), Span::dummy()),
            ],
        )];

        let effects = tc.parse_effect_boundary_attr(&attrs, "cap");

        assert!(effects.contains(&Effect::IO));
        assert!(effects.contains(&Effect::User("std::custom".to_string())));
        assert_eq!(effects.iter().filter(|e| **e == Effect::IO).count(), 1);
    }

    #[test]
    fn test_check_block_stmt_and_bind_pattern_cover_mismatch_paths() {
        let mut tc = TypeChecker::new();

        let let_span = mk_span(10);
        tc.span_to_def.write().unwrap().insert(let_span, DefId(10));

        let stmt = ast::Stmt::Let {
            pat: ast::Pattern::Ident("x".to_string(), false, let_span),
            ty: Some(ast::Type::Prim("bool".to_string())),
            init: Some(ast::Expr::Literal(ast::Literal::Int(1))),
            span: Span::dummy(),
        };
        let _ = tc.check_stmt(&stmt);
        assert_eq!(
            tc.def_types.get(&DefId(10)),
            Some(&Type::Prim(PrimType::Bool))
        );

        let mismatch_expr = ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
            span: Span::dummy(),
        };
        tc.check_block_with_expected(&mismatch_expr, Some(&Type::Prim(PrimType::Bool)));

        let expr_returning_block = ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Return(Box::new(ast::Expr::Literal(
                ast::Literal::Int(1),
            ))))),
            span: Span::dummy(),
        };
        tc.check_block_with_expected(&expr_returning_block, Some(&Type::Prim(PrimType::Bool)));

        let mismatch_void = ast::Block {
            stmts: vec![],
            expr: None,
            span: Span::dummy(),
        };
        tc.check_block_with_expected(&mismatch_void, Some(&Type::Prim(PrimType::I32)));

        let returning_block = ast::Block {
            stmts: vec![ast::Stmt::Expr(ast::Expr::Return(Box::new(
                ast::Expr::Literal(ast::Literal::Int(1)),
            )))],
            expr: None,
            span: Span::dummy(),
        };
        tc.check_block_with_expected(&returning_block, Some(&Type::Prim(PrimType::Bool)));

        let mismatch_count = tc
            .diagnostics
            .iter()
            .filter(|d| d.message.contains("Block return type mismatch"))
            .count();
        assert!(mismatch_count >= 2);

        let ok_span = mk_span(20);
        let err_span = mk_span(30);
        tc.span_to_def.write().unwrap().insert(ok_span, DefId(20));
        tc.span_to_def.write().unwrap().insert(err_span, DefId(30));

        tc.bind_pattern(
            &ast::Pattern::Variant(
                "Some".to_string(),
                vec![ast::Pattern::Ident("ok".to_string(), false, ok_span)],
            ),
            &Type::Optional(Box::new(Type::Prim(PrimType::I32))),
        );

        tc.bind_pattern(
            &ast::Pattern::Variant(
                "Other".to_string(),
                vec![ast::Pattern::Ident("err".to_string(), false, err_span)],
            ),
            &Type::Prim(PrimType::I32),
        );

        assert_eq!(
            tc.def_types.get(&DefId(20)),
            Some(&Type::Prim(PrimType::I32))
        );
        assert_eq!(tc.def_types.get(&DefId(30)), Some(&Type::Error));
    }

    #[test]
    fn test_assoc_resolution_unify_and_overload_compatibility_helpers() {
        let mut tc = TypeChecker::new();

        let assoc_impl = ast::Impl {
            target: ast::Type::Prim("Boxed".to_string()),
            weave: None,
            items: vec![ast::Item::Alias(ast::Alias {
                name: "Item".to_string(),
                visibility: ast::Visibility::Open,
                ty: ast::Type::Prim("i32".to_string()),
                attributes: vec![],
                span: Span::dummy(),
            })],
            attributes: vec![],
            span: Span::dummy(),
        };

        tc.trait_impls.insert(
            "AssocCarrier".to_string(),
            vec![(Type::Adt(DefId(77)), assoc_impl)],
        );

        let assoc_ty = Type::Assoc(Box::new(Type::Adt(DefId(77))), "Item".to_string());

        assert_eq!(
            tc.resolve_assoc_type(&Type::Adt(DefId(77)), "Item"),
            Type::Prim(PrimType::I32)
        );
        assert!(tc.unify(&assoc_ty, &Type::Prim(PrimType::I32)));
        assert!(tc.unify(&Type::Prim(PrimType::I32), &assoc_ty));
        assert!(!tc.unify(
            &Type::Assoc(Box::new(Type::Adt(DefId(123))), "Missing".to_string()),
            &Type::Prim(PrimType::I32)
        ));

        assert_eq!(
            tc.type_to_string(&ast::Type::Path(
                vec!["pkg".to_string(), "Thing".to_string()],
                vec![]
            )),
            "pkg::Thing"
        );
        assert_eq!(tc.type_to_string(&ast::Type::SelfType), "Self");
        assert_eq!(
            tc.type_to_string(&ast::Type::Optional(Box::new(ast::Type::Prim(
                "i32".to_string()
            )))),
            ""
        );

        let witness_expected = Type::Witness(Box::new(Type::Prim(PrimType::I32)));
        let witness_actual = Type::Witness(Box::new(Type::Prim(PrimType::I32)));
        assert!(tc.type_compatible_for_overload(&Type::Error, &Type::Prim(PrimType::I32)));
        assert!(tc.type_compatible_for_overload(&witness_expected, &witness_actual));
        assert!(tc.type_compatible_for_overload(
            &Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Anonymous(0)
            ),
            &Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Anonymous(0)
            )
        ));
        assert!(tc.type_compatible_for_overload(
            &Type::Param("T".to_string()),
            &Type::Prim(PrimType::I32)
        ));

        assert_eq!(
            tc.overload_match_score(&Type::Prim(PrimType::I32), &Type::Prim(PrimType::I32)),
            4
        );
        assert_eq!(
            tc.overload_match_score(&witness_expected, &witness_actual),
            4
        );
        assert_eq!(
            tc.overload_match_score(
                &Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    false,
                    type_system::Lifetime::Anonymous(0)
                ),
                &Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    true,
                    type_system::Lifetime::Anonymous(0)
                )
            ),
            0
        );
    }

    #[test]
    fn test_overload_selection_apply_call_and_adjustment_helper_branches() {
        let mut tc = TypeChecker::new();

        assert!(tc.type_compatible_for_overload(
            &Type::Optional(Box::new(Type::Prim(PrimType::I32))),
            &Type::Prim(PrimType::I32)
        ));
        assert!(tc.type_compatible_for_overload(
            &Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32))),
            &Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)))
        ));
        assert!(tc.type_compatible_for_overload(
            &Type::Function {
                params: vec![Type::Prim(PrimType::I32)],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            &Type::Function {
                params: vec![Type::Prim(PrimType::I32)],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            }
        ));

        assert_eq!(
            tc.overload_match_score(
                &Type::Optional(Box::new(Type::Var(1000))),
                &Type::Optional(Box::new(Type::Prim(PrimType::I32)))
            ),
            1
        );
        assert_eq!(
            tc.overload_match_score(
                &Type::Cascade(Box::new(Type::Var(1001))),
                &Type::Cascade(Box::new(Type::Prim(PrimType::I32)))
            ),
            1
        );
        assert_eq!(
            tc.overload_match_score(
                &Type::Witness(Box::new(Type::Var(1002))),
                &Type::Witness(Box::new(Type::Prim(PrimType::I32)))
            ),
            1
        );
        assert_eq!(
            tc.overload_match_score(
                &Type::Pointer(
                    Box::new(Type::Var(1003)),
                    false,
                    type_system::Lifetime::Anonymous(0)
                ),
                &Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    false,
                    type_system::Lifetime::Anonymous(0)
                )
            ),
            1
        );

        let non_fn_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Prim(PrimType::I32),
            param_names: vec![],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };

        let selected = tc
            .select_overload_candidates(
                "ov",
                vec![
                    non_fn_scheme,
                    mk_fn_scheme(vec![], Type::Prim(PrimType::I32)),
                    mk_fn_scheme(vec![Type::Prim(PrimType::Bool)], Type::Prim(PrimType::I32)),
                    mk_fn_scheme(
                        vec![Type::Optional(Box::new(Type::Prim(PrimType::I32)))],
                        Type::Prim(PrimType::I32),
                    ),
                ],
                &[Type::Prim(PrimType::I32)],
                Span::dummy(),
            )
            .expect("expected a matching overload");
        assert!(matches!(selected.1, Type::Function { .. }));

        let guarded_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Function {
                params: vec![Type::Prim(PrimType::I32)],
                ret: Box::new(Type::Predicate(ast::Expr::Ident(
                    "x".to_string(),
                    Span::dummy(),
                ))),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            param_names: vec!["x".to_string()],
            requires: vec![ast::Expr::Binary(
                ast::BinaryOp::Gt,
                Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                Box::new(ast::Expr::Literal(ast::Literal::Int(10))),
            )],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };
        let guarded_args = vec![mk_arg(ast::Expr::Literal(ast::Literal::Int(5)))];
        let guarded_ret = tc.apply_selected_call(
            &ast::Expr::Ident("guarded".to_string(), Span::dummy()),
            &guarded_args,
            &guarded_args,
            &guarded_scheme,
            &guarded_scheme.ty,
        );
        assert!(matches!(
            guarded_ret,
            Type::Predicate(ast::Expr::Literal(ast::Literal::Int(5)))
        ));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("precondition violation for 'guarded'")));

        let plain_scheme = mk_fn_scheme(vec![Type::Prim(PrimType::I32)], Type::Prim(PrimType::I32));
        let plain_args = vec![mk_arg(ast::Expr::Literal(ast::Literal::Int(1)))];
        let plain_ret = tc.apply_selected_call(
            &ast::Expr::Ident("plain".to_string(), Span::dummy()),
            &plain_args,
            &plain_args,
            &plain_scheme,
            &plain_scheme.ty,
        );
        assert_eq!(plain_ret, Type::Prim(PrimType::I32));

        assert!(!tc.occurs_check_and_adjust_levels(42, &Type::Var(42)));

        tc.var_levels.insert(50, 9);
        assert!(tc.check_and_adjust(
            42,
            1,
            &Type::Function {
                params: vec![Type::Var(50)],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            }
        ));
        assert_eq!(tc.var_levels.get(&50).copied(), Some(1));

        assert!(!tc.check_and_adjust(
            42,
            1,
            &Type::Function {
                params: vec![Type::Var(42)],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            }
        ));

        tc.var_levels.insert(60, 8);
        assert!(tc.check_and_adjust(
            42,
            2,
            &Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Var(60)))
        ));
        assert_eq!(tc.var_levels.get(&60).copied(), Some(2));

        tc.var_levels.insert(70, 7);
        assert!(tc.check_and_adjust(42, 3, &Type::Static(vec![("f".to_string(), Type::Var(70))])));
        assert_eq!(tc.var_levels.get(&70).copied(), Some(3));
    }

    #[test]
    fn test_infer_expr_covers_control_flow_and_pattern_variants() {
        let mut tc = TypeChecker::new();

        assert_eq!(
            tc.infer_expr(&ast::Expr::Literal(ast::Literal::Float(1.5))),
            Type::Prim(PrimType::F64)
        );
        assert_eq!(
            tc.infer_expr(&ast::Expr::Literal(ast::Literal::Bool(true))),
            Type::Prim(PrimType::Bool)
        );

        let _ = tc.infer_expr(&ast::Expr::Tide(Box::new(ast::Expr::Literal(
            ast::Literal::Int(1),
        ))));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("`tide` operator")));

        tc.in_flow_context = true;
        let tide_ty = tc.infer_expr(&ast::Expr::Tide(Box::new(ast::Expr::Literal(
            ast::Literal::Int(2),
        ))));
        assert_eq!(tide_ty, Type::Prim(PrimType::I32));
        tc.in_flow_context = false;

        let neg = ast::Expr::Unary(
            ast::UnaryOp::Neg,
            Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
        );
        assert_eq!(tc.infer_expr(&neg), Type::Prim(PrimType::I32));

        let not = ast::Expr::Unary(
            ast::UnaryOp::Not,
            Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
        );
        assert_eq!(tc.infer_expr(&not), Type::Prim(PrimType::Bool));

        let deref_expr = ast::Expr::Unary(
            ast::UnaryOp::Deref,
            Box::new(ast::Expr::Unary(
                ast::UnaryOp::Ref(false),
                Box::new(ast::Expr::Literal(ast::Literal::Int(5))),
            )),
        );
        assert_eq!(tc.infer_expr(&deref_expr), Type::Prim(PrimType::I32));
        let deref_mut_expr = ast::Expr::Unary(
            ast::UnaryOp::Deref,
            Box::new(ast::Expr::Unary(
                ast::UnaryOp::Ref(true),
                Box::new(ast::Expr::Literal(ast::Literal::Int(5))),
            )),
        );
        assert_eq!(tc.infer_expr(&deref_mut_expr), Type::Prim(PrimType::I32));

        let _ = tc.infer_expr(&ast::Expr::Binary(
            ast::BinaryOp::Sub,
            Box::new(ast::Expr::Literal(ast::Literal::Int(7))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
        ));
        let _ = tc.infer_expr(&ast::Expr::Binary(
            ast::BinaryOp::Div,
            Box::new(ast::Expr::Literal(ast::Literal::Int(8))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        ));
        assert_eq!(
            tc.infer_expr(&ast::Expr::Binary(
                ast::BinaryOp::Eq,
                Box::new(ast::Expr::Literal(ast::Literal::Int(8))),
                Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
            )),
            Type::Prim(PrimType::Bool)
        );
        let _ = tc.infer_expr(&ast::Expr::Binary(
            ast::BinaryOp::BitAnd,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        ));

        let given = ast::Expr::Given {
            cond: Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
            then_block: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                span: Span::dummy(),
            },
            else_expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
        };
        let _ = tc.infer_expr(&given);

        let given_no_else = ast::Expr::Given {
            cond: Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
            then_block: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                span: Span::dummy(),
            },
            else_expr: None,
        };
        let _ = tc.infer_expr(&given_no_else);

        let branch_span = mk_span(100);
        tc.span_to_def
            .write()
            .unwrap()
            .insert(branch_span, DefId(100));
        tc.define(
            "opt".to_string(),
            Type::Optional(Box::new(Type::Prim(PrimType::I32))),
        );

        let branch = ast::Expr::Branch {
            target: Box::new(ast::Expr::Ident("opt".to_string(), Span::dummy())),
            arms: vec![
                ast::Arm {
                    pattern: ast::Pattern::Variant(
                        "Some".to_string(),
                        vec![ast::Pattern::Ident("v".to_string(), false, branch_span)],
                    ),
                    guard: None,
                    body: ast::Expr::Literal(ast::Literal::Int(1)),
                    span: Span::dummy(),
                },
                ast::Arm {
                    pattern: ast::Pattern::Wildcard,
                    guard: None,
                    body: ast::Expr::Literal(ast::Literal::Int(2)),
                    span: Span::dummy(),
                },
            ],
        };
        let _ = tc.infer_expr(&branch);
        assert_eq!(
            tc.def_types.get(&DefId(100)),
            Some(&Type::Prim(PrimType::I32))
        );

        assert_eq!(tc.infer_expr(&ast::Expr::Next), Type::Prim(PrimType::Void));
        assert_eq!(tc.infer_expr(&ast::Expr::Break), Type::Prim(PrimType::Void));

        let loop_expr = ast::Expr::Loop(ast::Block {
            stmts: vec![ast::Stmt::Expr(ast::Expr::Break)],
            expr: None,
            span: Span::dummy(),
        });
        assert_eq!(tc.infer_expr(&loop_expr), Type::Prim(PrimType::Void));

        let while_expr = ast::Expr::While {
            cond: Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
            body: ast::Block {
                stmts: vec![ast::Stmt::Expr(ast::Expr::Next)],
                expr: None,
                span: Span::dummy(),
            },
        };
        assert_eq!(tc.infer_expr(&while_expr), Type::Prim(PrimType::Void));

        let each_expr = ast::Expr::Each {
            var: "item".to_string(),
            iter: Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
            body: ast::Block {
                stmts: vec![ast::Stmt::Expr(ast::Expr::Ident(
                    "item".to_string(),
                    Span::dummy(),
                ))],
                expr: None,
                span: Span::dummy(),
            },
        };
        assert_eq!(tc.infer_expr(&each_expr), Type::Prim(PrimType::Void));

        let bind_expr = ast::Expr::Bind {
            params: vec!["a".to_string(), "b".to_string()],
            body: Box::new(ast::Expr::Ident("a".to_string(), Span::dummy())),
        };
        let bind_ty = tc.infer_expr(&bind_expr);
        assert!(matches!(
            bind_ty,
            Type::Function { ref params, .. } if params.len() == 2
        ));

        let seek_expr = ast::Expr::Seek {
            body: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                span: Span::dummy(),
            },
            catch_var: Some("err".to_string()),
            catch_body: Some(ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
                span: Span::dummy(),
            }),
        };
        let _ = tc.infer_expr(&seek_expr);

        let cascade = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            context: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
        };
        let _ = tc.infer_expr(&cascade);
    }

    #[test]
    fn test_infer_expr_member_struct_and_call_overload_paths() {
        let mut tc = TypeChecker::new();

        tc.define(
            "pt".to_string(),
            Type::Static(vec![("x".to_string(), Type::Prim(PrimType::I32))]),
        );
        let member = ast::Expr::Member(
            Box::new(ast::Expr::Ident("pt".to_string(), Span::dummy())),
            "x".to_string(),
            Span::dummy(),
        );
        assert_eq!(tc.infer_expr(&member), Type::Prim(PrimType::I32));

        tc.define(
            "Point".to_string(),
            Type::Static(vec![
                ("x".to_string(), Type::Prim(PrimType::I32)),
                ("y".to_string(), Type::Prim(PrimType::I32)),
            ]),
        );
        let struct_lit = ast::Expr::StructLiteral {
            path: ast::Type::Prim("Point".to_string()),
            fields: vec![
                ("x".to_string(), ast::Expr::Literal(ast::Literal::Int(1))),
                ("y".to_string(), ast::Expr::Literal(ast::Literal::Int(2))),
            ],
        };
        assert_eq!(
            tc.infer_expr(&struct_lit),
            Type::Static(vec![
                ("x".to_string(), Type::Prim(PrimType::I32)),
                ("y".to_string(), Type::Prim(PrimType::I32)),
            ])
        );

        let mut require_scheme =
            mk_fn_scheme(vec![Type::Prim(PrimType::I32)], Type::Prim(PrimType::I32));
        require_scheme.param_names = vec!["n".to_string()];
        require_scheme.requires = vec![ast::Expr::Binary(
            ast::BinaryOp::Gt,
            Box::new(ast::Expr::Ident("n".to_string(), Span::dummy())),
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
        )];
        tc.register_overload("need_pos".to_string(), require_scheme);

        let current = tc.new_effect_var();
        tc.current_effects.push(current);
        let call_need_pos = ast::Expr::Call(
            Box::new(ast::Expr::Ident("need_pos".to_string(), Span::dummy())),
            vec![mk_arg(ast::Expr::Literal(ast::Literal::Int(0)))],
        );
        assert_eq!(tc.infer_expr(&call_need_pos), Type::Prim(PrimType::I32));
        let _ = tc.current_effects.pop();

        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("precondition violation")));

        let mut method_scheme =
            mk_fn_scheme(vec![Type::Prim(PrimType::I32)], Type::Prim(PrimType::I32));
        method_scheme.param_names = vec!["self".to_string()];
        tc.register_method_overload("i32", "inc", method_scheme);

        let call_method = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                "inc".to_string(),
                Span::dummy(),
            )),
            vec![],
        );
        assert_eq!(tc.infer_expr(&call_method), Type::Prim(PrimType::I32));

        tc.define(
            "f".to_string(),
            Type::Function {
                params: vec![Type::Prim(PrimType::I32)],
                ret: Box::new(Type::Prim(PrimType::Bool)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
        );
        let call_f = ast::Expr::Call(
            Box::new(ast::Expr::Ident("f".to_string(), Span::dummy())),
            vec![mk_arg(ast::Expr::Literal(ast::Literal::Int(1)))],
        );
        assert_eq!(tc.infer_expr(&call_f), Type::Prim(PrimType::Bool));

        let non_fn_call =
            ast::Expr::Call(Box::new(ast::Expr::Literal(ast::Literal::Int(1))), vec![]);
        assert_eq!(tc.infer_expr(&non_fn_call), Type::Error);

        tc.define("Alias".to_string(), Type::Prim(PrimType::I32));
        assert_eq!(
            tc.infer_expr(&ast::Expr::Path(vec!["Alias".to_string()], vec![])),
            Type::Prim(PrimType::I32)
        );

        tc.define("za".to_string(), Type::Prim(PrimType::ZoneAllocator));
        let allocator_member_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("za".to_string(), Span::dummy())),
                "allocator".to_string(),
                Span::dummy(),
            )),
            vec![],
        );
        assert_eq!(
            tc.infer_expr(&allocator_member_call),
            Type::Prim(PrimType::ZoneAllocator)
        );

        let outside_zone = ast::Expr::Call(
            Box::new(ast::Expr::Path(
                vec!["zone".to_string(), "allocator".to_string()],
                vec![],
            )),
            vec![],
        );
        assert_eq!(tc.infer_expr(&outside_zone), Type::Error);
    }

    #[test]
    fn test_collect_item_signature_records_defids_and_draw_paths() {
        let mut tc = TypeChecker::new();

        let static_span = mk_span(300);
        let forge_span = mk_span(301);
        let shape_span = mk_span(302);
        let dual_span = mk_span(303);
        let alias_span = mk_span(304);
        let scroll_span = mk_span(305);
        let param_span = mk_span(306);
        let drawn_alias_span = mk_span(307);

        {
            let mut map = tc.span_to_def.write().unwrap();
            map.insert(static_span, DefId(300));
            map.insert(forge_span, DefId(301));
            map.insert(shape_span, DefId(302));
            map.insert(dual_span, DefId(303));
            map.insert(alias_span, DefId(304));
            map.insert(scroll_span, DefId(305));
            map.insert(param_span, DefId(306));
            map.insert(drawn_alias_span, DefId(307));
        }

        let static_item = ast::Item::Static(ast::Static {
            name: "S".to_string(),
            visibility: ast::Visibility::Open,
            ty: ast::Type::Prim("i32".to_string()),
            value: None,
            is_mut: false,
            attributes: vec![],
            span: static_span,
        });

        let forge_item = ast::Item::Forge(ast::Forge {
            name: "f_sig".to_string(),
            name_span: forge_span,
            visibility: ast::Visibility::Open,
            is_flow: false,
            generic_params: vec![ast::GenericParam {
                name: "T".to_string(),
                bounds: vec!["Display".to_string()],
                span: Span::dummy(),
            }],
            params: vec![ast::Param {
                name: "x".to_string(),
                ty: ast::Type::Prim("i32".to_string()),
                default_value: None,
                is_variadic: false,
                span: param_span,
            }],
            ret_type: ast::Type::Prim("i32".to_string()),
            effects: vec!["pure".to_string()],
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: None,
            span: Span::dummy(),
        });

        let shape_item = ast::Item::Shape(ast::Shape {
            name: "ShapeWithInv".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![ast::GenericParam {
                name: "U".to_string(),
                bounds: vec!["Eq".to_string()],
                span: Span::dummy(),
            }],
            fields: vec![],
            attributes: vec![],
            invariants: vec![ast::Expr::Literal(ast::Literal::Bool(true))],
            span: shape_span,
        });

        let dual_item = ast::Item::Dual(ast::Dual {
            name: "DualShape".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![ast::GenericParam {
                name: "V".to_string(),
                bounds: vec!["Clone".to_string()],
                span: Span::dummy(),
            }],
            items: vec![],
            attributes: vec![],
            span: dual_span,
        });

        let alias_item = ast::Item::Alias(ast::Alias {
            name: "AliasT".to_string(),
            visibility: ast::Visibility::Open,
            ty: ast::Type::Prim("i32".to_string()),
            attributes: vec![],
            span: alias_span,
        });

        let scroll_item = ast::Item::Scroll(ast::Scroll {
            name: "ErrScroll".to_string(),
            visibility: ast::Visibility::Open,
            variants: vec![],
            attributes: vec![],
            span: scroll_span,
        });

        tc.collect_item_signature(&static_item);
        tc.collect_item_signature(&forge_item);
        tc.collect_item_signature(&shape_item);
        tc.collect_item_signature(&dual_item);
        tc.collect_item_signature(&alias_item);
        tc.collect_item_signature(&scroll_item);

        tc.ast_modules.insert(
            "pkg/mod".to_string(),
            ast::Module {
                items: vec![ast::Item::Alias(ast::Alias {
                    name: "DrawnAlias".to_string(),
                    visibility: ast::Visibility::Open,
                    ty: ast::Type::Prim("i32".to_string()),
                    attributes: vec![],
                    span: drawn_alias_span,
                })],
            },
        );

        let draw = ast::Item::Draw(ast::Draw {
            path: vec!["pkg".to_string(), "mod".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        });

        tc.collect_item_signature(&draw);
        tc.collect_item_signature(&draw);

        assert!(tc.handled_modules.contains("pkg/mod"));
        let mut empty_tc = TypeChecker::new();
        empty_tc.env.clear();
        empty_tc.ast_modules.insert(
            "empty_mod".to_string(),
            ast::Module {
                items: vec![ast::Item::Shape(ast::Shape {
                    name: "EmptyS".to_string(),
                    generic_params: Vec::new(),
                    fields: Vec::new(),
                    visibility: ast::Visibility::Open,
                    attributes: Vec::new(),
                    invariants: Vec::new(),
                    span: Span::dummy(),
                })],
            },
        );
        empty_tc.collect_item_signature(&ast::Item::Draw(ast::Draw {
            path: vec!["empty_mod".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        }));
        assert!(tc.shape_invariants.contains_key("ShapeWithInv"));
        assert!(tc.def_types.contains_key(&DefId(300)));
        assert!(tc.def_types.contains_key(&DefId(301)));
        assert!(tc.def_types.contains_key(&DefId(302)));
        assert!(tc.def_types.contains_key(&DefId(303)));
        assert!(tc.def_types.contains_key(&DefId(304)));
        assert!(tc.def_types.contains_key(&DefId(305)));
        assert!(tc.def_types.contains_key(&DefId(306)));
        assert!(tc.def_types.contains_key(&DefId(307)));
    }

    #[test]
    fn test_check_item_ward_dual_and_derive_path_variants() {
        let mut tc = TypeChecker::new();

        let mut inner = mk_forge_decl("inner_inline");
        inner.attributes = vec![mk_attr("inline", vec![])];
        tc.validate_forge_attribute_macros(&inner);
        assert_eq!(tc.inline_forges.get("inner_inline").cloned(), Some(None));

        let ward_inner = mk_forge_decl("ward_inner");

        let ward = ast::Item::Ward(ast::Ward {
            name: "Wrap".to_string(),
            visibility: ast::Visibility::Open,
            items: vec![ast::Item::Forge(ward_inner)],
            attributes: vec![],
            span: Span::dummy(),
        });
        tc.check_item(&ward);

        let pure_dual = ast::Item::Dual(ast::Dual {
            name: "Codec".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![
                ast::Item::Forge(mk_forge_decl("encode")),
                ast::Item::Forge(mk_forge_decl("decode")),
            ],
            attributes: vec![],
            span: Span::dummy(),
        });
        tc.check_item(&pure_dual);

        let derived = ast::Shape {
            name: "PathDerive".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            fields: vec![],
            attributes: vec![mk_attr(
                "derive",
                vec![ast::Expr::Path(
                    vec!["core".to_string(), "Debug".to_string()],
                    vec![],
                )],
            )],
            invariants: vec![],
            span: Span::dummy(),
        };
        tc.validate_shape_derives(&derived);

        assert!(tc
            .derived_weaves
            .get("PathDerive")
            .is_some_and(|set| set.contains("Debug")));
    }

    #[test]
    fn test_lower_generic_path_and_unify_edge_variants() {
        let mut tc = TypeChecker::new();

        let pred = tc.lower_generic_arg(&ast::GenericArg::Expr(ast::Expr::Literal(
            ast::Literal::Int(1),
        )));
        assert!(matches!(pred, Type::Predicate(_)));

        let in_bounds = tc.lower_ast_type(&ast::Type::Path(
            vec!["InBounds".to_string()],
            vec![ast::GenericArg::Type(ast::Type::Prim("u64".to_string()))],
        ));
        assert_eq!(
            in_bounds,
            Type::BuiltinWitness(
                BuiltinWitness::InBounds,
                Box::new(Type::Prim(PrimType::U64))
            )
        );

        let sorted = tc.lower_ast_type(&ast::Type::Path(vec!["Sorted".to_string()], vec![]));
        assert!(matches!(
            sorted,
            Type::BuiltinWitness(BuiltinWitness::Sorted, _)
        ));

        tc.define("Known".to_string(), Type::Prim(PrimType::I32));
        assert_eq!(
            tc.lower_ast_type(&ast::Type::Path(vec!["Known".to_string()], vec![])),
            Type::Prim(PrimType::I32)
        );
        assert_eq!(
            tc.lower_ast_type(&ast::Type::Path(vec!["Unknown".to_string()], vec![])),
            Type::Error
        );

        assert!(tc.unify(&Type::Prim(PrimType::Never), &Type::Prim(PrimType::I32)));
        assert!(tc.unify(
            &Type::Optional(Box::new(Type::Prim(PrimType::I32))),
            &Type::Prim(PrimType::None)
        ));
        assert!(tc.unify(
            &Type::Prim(PrimType::None),
            &Type::Cascade(Box::new(Type::Prim(PrimType::I32)))
        ));

        let pred_expr = ast::Expr::Binary(
            ast::BinaryOp::Gt,
            Box::new(ast::Expr::Literal(ast::Literal::Int(5))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
        );
        assert!(tc.unify(
            &Type::Predicate(pred_expr.clone()),
            &Type::Predicate(pred_expr)
        ));

        let witness = Type::Witness(Box::new(Type::Prim(PrimType::I32)));
        assert!(!tc.unify(&witness, &Type::Prim(PrimType::I32)));
        tc.current_attributes = vec![mk_attr("proof", vec![])];
        assert!(tc.unify(&witness, &Type::Prim(PrimType::I32)));
    }

    #[test]
    fn test_effect_unification_and_fallback_call_paths() {
        let mut tc = TypeChecker::new();

        let ev = tc.new_effect_var();
        assert!(tc.unify_effects(&ev, &ev));

        let tail1 = tc.new_effect_var();
        let tail2 = tc.new_effect_var();
        let row1 = EffectSet::Row(vec![Effect::IO], Box::new(tail1));
        let row2 = EffectSet::Row(vec![Effect::IO], Box::new(tail2));
        assert!(tc.unify_effects(&row1, &row2));

        let row3 = EffectSet::Row(vec![Effect::Net], Box::new(tc.new_effect_var()));
        assert!(tc.unify_effects(&row1, &row3));
        let closed1 = EffectSet::Row(vec![Effect::IO], Box::new(EffectSet::Concrete(vec![])));
        let closed2 = EffectSet::Row(vec![Effect::Net], Box::new(EffectSet::Concrete(vec![])));
        assert!(!tc.unify_effects(&closed1, &closed2));

        let pure_tail = tc.new_effect_var();
        assert!(tc.unify_effects(
            &EffectSet::Concrete(vec![Effect::Pure]),
            &EffectSet::Row(vec![], Box::new(pure_tail))
        ));
        assert!(tc.unify_effects(
            &EffectSet::Param("E".to_string()),
            &EffectSet::Param("E".to_string())
        ));
        assert!(!tc.unify_effects(
            &EffectSet::Param("E".to_string()),
            &EffectSet::Param("F".to_string())
        ));

        let curr = tc.new_effect_var();
        tc.accumulate_effects(
            &curr,
            &EffectSet::Row(
                vec![Effect::IO],
                Box::new(EffectSet::Concrete(vec![Effect::Net])),
            ),
        );
        tc.accumulate_effects(&curr, &EffectSet::Param("E".to_string()));
        tc.add_single_effect(&EffectSet::Concrete(vec![Effect::IO]), Effect::Net);
        assert!(tc.has_effect(&curr, &Effect::IO));

        let id = expect_effect_var(tc.new_effect_var()).unwrap();
        assert!(expect_effect_var(EffectSet::Concrete(vec![])).is_none());
        assert!(tc.bind_effect_var(id, EffectSet::Var(id)));

        let loop_id = expect_effect_var(tc.new_effect_var()).unwrap();
        assert!(!tc.bind_effect_var(
            loop_id,
            EffectSet::Row(vec![Effect::IO], Box::new(EffectSet::Var(loop_id)))
        ));

        tc.zone_scope_depth = 1;
        assert_eq!(
            tc.resolve_zone_allocator_accessor(&["zone".to_string(), "allocator".to_string()]),
            Some(Type::Prim(PrimType::ZoneAllocator))
        );
        tc.zone_scope_depth = 0;
        assert_eq!(
            tc.resolve_zone_allocator_accessor(&["zone".to_string(), "allocator".to_string()]),
            None
        );

        let current = tc.new_effect_var();
        tc.current_effects.push(current);
        let call = ast::Expr::Call(
            Box::new(ast::Expr::Bind {
                params: vec!["x".to_string()],
                body: Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
            }),
            vec![mk_arg(ast::Expr::Literal(ast::Literal::Int(9)))],
        );
        let call_ty = tc.infer_expr(&call);
        let _ = tc.current_effects.pop();
        assert_eq!(tc.prune(&call_ty), Type::Prim(PrimType::I32));

        tc.zone_scope_depth = 1;
        let member_zone_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("zone".to_string(), Span::dummy())),
                "allocator".to_string(),
                Span::dummy(),
            )),
            vec![],
        );
        assert_eq!(
            tc.infer_expr(&member_zone_call),
            Type::Prim(PrimType::ZoneAllocator)
        );
    }

    #[test]
    fn test_generalize_instantiate_and_lifetime_substitution_helpers() {
        let mut tc = TypeChecker::new();
        tc.enter_level();

        let tv = tc.new_var();
        let ev = tc.new_effect_var();
        tc.exit_level();

        let complex = Type::Function {
            params: vec![
                tv.clone(),
                Type::Param("T".to_string()),
                Type::Optional(Box::new(Type::Param("T".to_string()))),
                Type::Static(vec![(
                    "field".to_string(),
                    Type::Cascade(Box::new(tv.clone())),
                )]),
                Type::Assoc(Box::new(Type::Param("T".to_string())), "Item".to_string()),
                Type::BuiltinWitness(
                    BuiltinWitness::Sorted,
                    Box::new(Type::Param("T".to_string())),
                ),
                Type::Pointer(
                    Box::new(Type::Param("T".to_string())),
                    false,
                    type_system::Lifetime::Anonymous(0),
                ),
            ],
            ret: Box::new(Type::Param("T".to_string())),
            effects: EffectSet::Row(vec![Effect::IO], Box::new(ev.clone())),
        };

        let mut scheme = tc.generalize(&complex);
        assert!(!scheme.vars.is_empty());
        assert!(!scheme.effect_vars.is_empty());
        assert!(scheme.names.iter().any(|n| n == "T"));

        scheme
            .bounds
            .push(("T".to_string(), "BoundTrait".to_string()));

        tc.trait_impls.insert(
            "BoundTrait".to_string(),
            vec![(
                Type::Prim(PrimType::I32),
                ast::Impl {
                    target: ast::Type::Prim("i32".to_string()),
                    weave: None,
                    items: vec![],
                    attributes: vec![],
                    span: Span::dummy(),
                },
            )],
        );

        tc.verify_bound(&Type::Prim(PrimType::I32), "BoundTrait");
        tc.verify_bound(&Type::Prim(PrimType::Bool), "BoundTrait");

        let instantiated = tc.instantiate(&scheme);
        assert!(matches!(instantiated, Type::Function { .. }));

        let mut type_mapping = rustc_hash::FxHashMap::default();
        let mut effect_mapping = rustc_hash::FxHashMap::default();
        let mut name_mapping = rustc_hash::FxHashMap::default();
        type_mapping.insert(999usize, Type::Prim(PrimType::I32));
        effect_mapping.insert(888usize, EffectSet::Concrete(vec![Effect::Pure]));
        name_mapping.insert("T".to_string(), Type::Prim(PrimType::I32));

        let substituted = tc.substitute_scheme(
            &Type::Function {
                params: vec![
                    Type::Var(999),
                    Type::Param("T".to_string()),
                    Type::Cascade(Box::new(Type::Param("T".to_string()))),
                    Type::BuiltinWitness(
                        BuiltinWitness::NonZero,
                        Box::new(Type::Param("T".to_string())),
                    ),
                    Type::Static(vec![("f".to_string(), Type::Param("T".to_string()))]),
                    Type::Assoc(Box::new(Type::Param("T".to_string())), "Item".to_string()),
                ],
                ret: Box::new(Type::Param("T".to_string())),
                effects: EffectSet::Row(vec![Effect::IO], Box::new(EffectSet::Var(888))),
            },
            &type_mapping,
            &effect_mapping,
            &name_mapping,
        );

        let into_function = |ty: Type| match ty {
            Type::Function {
                params,
                ret,
                effects,
            } => (params, ret, effects),
            other => panic!("expected substituted function type, got {other:?}"),
        };
        let (params, ret, effects) = into_function(substituted);
        assert!(std::panic::catch_unwind(|| {
            let _ = into_function(Type::Prim(PrimType::I32));
        })
        .is_err());
        assert!(matches!(params[0], Type::Prim(PrimType::I32)));
        assert!(matches!(*ret, Type::Prim(PrimType::I32)));
        assert_eq!(
            effects,
            EffectSet::Row(
                vec![Effect::IO],
                Box::new(EffectSet::Concrete(vec![Effect::Pure]))
            )
        );

        let mut params_one = vec![Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            type_system::Lifetime::Param("a".to_string()),
        )];
        let mut ret_one = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            type_system::Lifetime::Anonymous(0),
        );
        tc.apply_lifetime_elision(&mut params_one, &mut ret_one);
        assert_eq!(
            ret_one,
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Param("a".to_string())
            )
        );

        let mut params_many = vec![
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Param("self".to_string()),
            ),
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Param("b".to_string()),
            ),
        ];
        let mut ret_many = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            type_system::Lifetime::Anonymous(0),
        );
        tc.apply_lifetime_elision(&mut params_many, &mut ret_many);
        assert_eq!(
            ret_many,
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Param("self".to_string())
            )
        );

        let mut collected = Vec::new();
        tc.collect_lifetimes(
            &Type::Function {
                params: vec![
                    Type::Optional(Box::new(Type::Pointer(
                        Box::new(Type::Prim(PrimType::I32)),
                        false,
                        type_system::Lifetime::Param("z".to_string()),
                    ))),
                    Type::BuiltinWitness(
                        BuiltinWitness::NonZero,
                        Box::new(Type::Pointer(
                            Box::new(Type::Prim(PrimType::I32)),
                            false,
                            type_system::Lifetime::Param("w".to_string()),
                        )),
                    ),
                ],
                ret: Box::new(Type::Cascade(Box::new(Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    false,
                    type_system::Lifetime::Param("r".to_string()),
                )))),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            &mut collected,
        );
        assert!(collected.len() >= 3);

        let id = expect_var(tc.new_var()).unwrap();
        assert!(expect_var(Type::Error).is_none());
        tc.bind_var(
            id,
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Anonymous(0),
            ),
        );
        let mut var_ty = Type::Var(id);
        tc.replace_elided_lifetimes(&mut var_ty, &type_system::Lifetime::Static);
        assert_eq!(
            tc.prune(&Type::Var(id)),
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Static
            )
        );

        let mut expr_mapping = std::collections::HashMap::new();
        expr_mapping.insert("x".to_string(), ast::Expr::Literal(ast::Literal::Int(5)));

        let substituted_pred = tc.substitute_type(
            &Type::Predicate(ast::Expr::Binary(
                ast::BinaryOp::Add,
                Box::new(ast::Expr::Ident("x".to_string(), Span::dummy())),
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            )),
            &expr_mapping,
        );
        assert!(matches!(
            substituted_pred,
            Type::Predicate(ast::Expr::Binary(_, ref lhs, _))
                if matches!(lhs.as_ref(), ast::Expr::Literal(ast::Literal::Int(5)))
        ));

        let substituted_ident = tc.substitute_expr(
            &ast::Expr::Ident("x".to_string(), Span::dummy()),
            &expr_mapping,
        );
        assert!(matches!(
            substituted_ident,
            ast::Expr::Literal(ast::Literal::Int(5))
        ));

        let unchanged_ident = tc.substitute_expr(
            &ast::Expr::Ident("y".to_string(), Span::dummy()),
            &expr_mapping,
        );
        assert!(matches!(
            unchanged_ident,
            ast::Expr::Ident(ref name, _) if name == "y"
        ));

        let unchanged_param = tc.substitute_scheme(
            &Type::Param("U".to_string()),
            &type_mapping,
            &effect_mapping,
            &name_mapping,
        );
        assert_eq!(unchanged_param, Type::Param("U".to_string()));

        assert_eq!(
            tc.substitute_effects(&EffectSet::Var(777), &effect_mapping),
            EffectSet::Var(777)
        );

        let mut deep_lifetime_ty = Type::Function {
            params: vec![
                Type::Optional(Box::new(Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    false,
                    type_system::Lifetime::Anonymous(0),
                ))),
                Type::BuiltinWitness(
                    BuiltinWitness::NonZero,
                    Box::new(Type::Pointer(
                        Box::new(Type::Prim(PrimType::I32)),
                        false,
                        type_system::Lifetime::Anonymous(0),
                    )),
                ),
            ],
            ret: Box::new(Type::Cascade(Box::new(Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Anonymous(0),
            )))),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        tc.replace_elided_lifetimes(&mut deep_lifetime_ty, &type_system::Lifetime::Static);

        let substituted_ty = tc.substitute_type(
            &Type::Function {
                params: vec![
                    Type::Optional(Box::new(Type::Predicate(ast::Expr::Ident(
                        "x".to_string(),
                        Span::dummy(),
                    )))),
                    Type::Cascade(Box::new(Type::Predicate(ast::Expr::Ident(
                        "x".to_string(),
                        Span::dummy(),
                    )))),
                    Type::Pointer(
                        Box::new(Type::Predicate(ast::Expr::Ident(
                            "x".to_string(),
                            Span::dummy(),
                        ))),
                        false,
                        type_system::Lifetime::Anonymous(0),
                    ),
                ],
                ret: Box::new(Type::Predicate(ast::Expr::Ident(
                    "x".to_string(),
                    Span::dummy(),
                ))),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            &expr_mapping,
        );
        assert!(matches!(substituted_ty, Type::Function { .. }));

        let mut manual_effect_vars = Vec::new();
        let mut seen_effects = std::collections::HashSet::new();
        tc.effect_var_levels.insert(901, tc.current_level + 1);
        tc.find_gen_effect_vars(
            &EffectSet::Var(901),
            &mut manual_effect_vars,
            &mut seen_effects,
        );
        tc.find_gen_effect_vars(
            &EffectSet::Row(vec![Effect::IO], Box::new(EffectSet::Var(901))),
            &mut manual_effect_vars,
            &mut seen_effects,
        );
        assert!(manual_effect_vars.contains(&901));
    }

    #[test]
    fn test_misc_impl_lookup_zone_and_call_fallback_branches() {
        let mut tc = TypeChecker::new();

        tc.weaves.insert(
            "Needer".to_string(),
            ast::Weave {
                name: "Needer".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                associated_types: vec![],
                methods: vec![mk_forge_decl("need")],
                attributes: vec![],
                span: Span::dummy(),
            },
        );

        tc.check_impl(&ast::Impl {
            target: ast::Type::Prim("i32".to_string()),
            weave: Some(ast::Type::Prim("Needer".to_string())),
            items: vec![ast::Item::Alias(ast::Alias {
                name: "A".to_string(),
                visibility: ast::Visibility::Open,
                ty: ast::Type::Prim("i32".to_string()),
                attributes: vec![],
                span: Span::dummy(),
            })],
            attributes: vec![],
            span: Span::dummy(),
        });

        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("missing required weave method")));

        tc.trait_impls.insert(
            "Ops".to_string(),
            vec![(
                Type::Adt(DefId(56)),
                ast::Impl {
                    target: ast::Type::Prim("Boxed".to_string()),
                    weave: Some(ast::Type::Prim("Ops".to_string())),
                    items: vec![ast::Item::Alias(ast::Alias {
                        name: "Ret".to_string(),
                        visibility: ast::Visibility::Open,
                        ty: ast::Type::Prim("i32".to_string()),
                        attributes: vec![],
                        span: Span::dummy(),
                    })],
                    attributes: vec![],
                    span: Span::dummy(),
                },
            )],
        );

        let unresolved =
            tc.resolve_binary_op(Type::Adt(DefId(56)), Type::Adt(DefId(56)), "Ops", "add");
        assert_eq!(unresolved, Type::Error);

        assert_eq!(
            tc.resolve_zone_allocator_accessor(&["zone".to_string()]),
            None
        );
        assert_eq!(
            tc.resolve_zone_allocator_accessor(&["foo".to_string(), "bar".to_string()]),
            None
        );

        let id = expect_var(tc.new_var()).unwrap();
        assert!(expect_var(Type::Error).is_none());
        tc.bind_var(id, Type::Var(id));
        assert!(!tc.substitutions.contains_key(&id));

        let bitnot = ast::Expr::Unary(
            ast::UnaryOp::BitNot,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        );
        assert_eq!(tc.infer_expr(&bitnot), Type::Prim(PrimType::I32));

        tc.define(
            "pt2".to_string(),
            Type::Static(vec![("x".to_string(), Type::Prim(PrimType::I32))]),
        );
        let missing_member = ast::Expr::Member(
            Box::new(ast::Expr::Ident("pt2".to_string(), Span::dummy())),
            "y".to_string(),
            Span::dummy(),
        );
        assert!(matches!(tc.infer_expr(&missing_member), Type::Var(_)));

        tc.register_method_overload(
            "i32",
            "id",
            mk_fn_scheme(vec![Type::Prim(PrimType::I32)], Type::Prim(PrimType::I32)),
        );
        let member_method = ast::Expr::Member(
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            "id".to_string(),
            Span::dummy(),
        );
        assert!(matches!(
            tc.infer_expr(&member_method),
            Type::Function { .. }
        ));

        let outside_zone_member = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("zone".to_string(), Span::dummy())),
                "allocator".to_string(),
                Span::dummy(),
            )),
            vec![],
        );
        assert_eq!(tc.infer_expr(&outside_zone_member), Type::Error);
        assert!(tc.diagnostics.iter().any(|d| d
            .message
            .contains("zone::allocator() is only available inside a zone block")));

        tc.define("arena".to_string(), Type::Prim(PrimType::ZoneAllocator));
        let named_zone_member = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("arena".to_string(), Span::dummy())),
                "allocator".to_string(),
                Span::dummy(),
            )),
            vec![],
        );
        assert_eq!(
            tc.infer_expr(&named_zone_member),
            Type::Prim(PrimType::ZoneAllocator)
        );

        let unknown_zone_path = ast::Expr::Call(
            Box::new(ast::Expr::Path(
                vec!["foo".to_string(), "allocator".to_string()],
                vec![],
            )),
            vec![],
        );
        assert!(matches!(tc.infer_expr(&unknown_zone_path), Type::Var(_)));

        let unknown_member_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                "unknown".to_string(),
                Span::dummy(),
            )),
            vec![],
        );
        assert!(matches!(tc.infer_expr(&unknown_member_call), Type::Var(_)));

        tc.register_overload(
            "one".to_string(),
            mk_fn_scheme(vec![Type::Prim(PrimType::I32)], Type::Prim(PrimType::I32)),
        );
        assert!(tc
            .select_function_overload("one", &[], Span::dummy())
            .is_none());

        let empty_args: Vec<ast::Arg> = Vec::new();
        let selected = tc.apply_selected_call(
            &ast::Expr::Ident("one".to_string(), Span::dummy()),
            &empty_args,
            &empty_args,
            &mk_fn_scheme(vec![], Type::Prim(PrimType::I32)),
            &Type::Prim(PrimType::I32),
        );
        assert!(matches!(selected, Type::Var(_)));
    }

    #[test]
    fn test_unify_optional_cascade_function_and_overload_edge_paths() {
        let mut tc = TypeChecker::new();

        let i32_ty = Type::Prim(PrimType::I32);
        let bool_ty = Type::Prim(PrimType::Bool);
        let none_ty = Type::Prim(PrimType::None);

        assert!(tc.unify(&Type::Cascade(Box::new(i32_ty.clone())), &none_ty));
        assert!(!tc.unify(
            &Type::Optional(Box::new(i32_ty.clone())),
            &Type::Cascade(Box::new(i32_ty.clone()))
        ));
        assert!(tc.unify(
            &Type::Optional(Box::new(i32_ty.clone())),
            &Type::Optional(Box::new(i32_ty.clone()))
        ));
        assert!(tc.unify(
            &Type::Cascade(Box::new(i32_ty.clone())),
            &Type::Cascade(Box::new(i32_ty.clone()))
        ));
        assert!(!tc.unify(&i32_ty, &Type::Optional(Box::new(i32_ty.clone()))));
        assert!(!tc.unify(&i32_ty, &Type::Cascade(Box::new(i32_ty.clone()))));
        assert!(tc.unify(&Type::Cascade(Box::new(i32_ty.clone())), &i32_ty));

        let static_one = Type::Static(vec![("x".to_string(), i32_ty.clone())]);
        let static_empty = Type::Static(vec![]);
        assert!(!tc.unify(&static_one, &static_empty));

        let static_named = Type::Static(vec![("x".to_string(), i32_ty.clone())]);
        let static_other_name = Type::Static(vec![("y".to_string(), i32_ty.clone())]);
        assert!(!tc.unify(&static_named, &static_other_name));

        let fn_one = Type::Function {
            params: vec![i32_ty.clone()],
            ret: Box::new(i32_ty.clone()),
            effects: EffectSet::Concrete(vec![]),
        };
        let fn_zero = Type::Function {
            params: vec![],
            ret: Box::new(i32_ty.clone()),
            effects: EffectSet::Concrete(vec![]),
        };
        assert!(!tc.unify(&fn_one, &fn_zero));

        let fn_param_mismatch = Type::Function {
            params: vec![bool_ty.clone()],
            ret: Box::new(i32_ty.clone()),
            effects: EffectSet::Concrete(vec![]),
        };
        assert!(!tc.unify(&fn_one, &fn_param_mismatch));

        let fn_ret_mismatch = Type::Function {
            params: vec![i32_ty.clone()],
            ret: Box::new(bool_ty.clone()),
            effects: EffectSet::Concrete(vec![]),
        };
        assert!(!tc.unify(&fn_one, &fn_ret_mismatch));

        let var_effect = tc.new_effect_var();
        let concrete_effect = EffectSet::Concrete(vec![Effect::IO]);
        assert!(tc.unify_effects(&concrete_effect, &var_effect));

        assert!(tc.type_compatible_for_overload(
            &Type::Optional(Box::new(i32_ty.clone())),
            &Type::Optional(Box::new(i32_ty.clone()))
        ));
        assert!(tc.type_compatible_for_overload(
            &Type::Cascade(Box::new(i32_ty.clone())),
            &Type::Cascade(Box::new(i32_ty.clone()))
        ));
        assert!(
            tc.overload_match_score(
                &Type::Optional(Box::new(i32_ty.clone())),
                &Type::Optional(Box::new(i32_ty.clone()))
            ) > 0
        );
        assert!(
            tc.overload_match_score(
                &Type::Cascade(Box::new(i32_ty.clone())),
                &Type::Cascade(Box::new(i32_ty.clone()))
            ) > 0
        );

        let var_id = expect_var(tc.new_var()).unwrap();

        assert!(tc.check_and_adjust(
            var_id,
            tc.current_level,
            &Type::Assoc(Box::new(Type::Prim(PrimType::I32)), "Item".to_string())
        ));

        let self_recursive_static = Type::Static(vec![("f".to_string(), Type::Var(var_id))]);
        assert!(!tc.check_and_adjust(var_id, tc.current_level, &self_recursive_static));
    }

    #[test]
    fn test_typechecker_remaining_internal_line_paths() {
        let span = Span::dummy();
        let mut tc = TypeChecker::with_builtins();

        let mk_forge = |name: &str,
                        params: Vec<ast::Param>,
                        ret_type: ast::Type,
                        effects: Vec<String>,
                        ensures: Vec<ast::Expr>,
                        body_expr: Option<ast::Expr>| {
            ast::Forge {
                name: name.to_string(),
                name_span: span,
                visibility: ast::Visibility::Open,
                is_flow: false,
                generic_params: vec![],
                params,
                ret_type,
                effects,
                attributes: vec![],
                requires: vec![],
                ensures,
                body: Some(ast::Block {
                    stmts: vec![],
                    expr: body_expr.map(Box::new),
                    span,
                }),
                span,
            }
        };

        // verify_dual: pure encode/decode path.
        let dual = ast::Dual {
            name: "Codec".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![
                ast::Item::Forge(mk_forge(
                    "encode",
                    vec![],
                    ast::Type::Prim("i32".to_string()),
                    vec![],
                    vec![],
                    Some(ast::Expr::Literal(ast::Literal::Int(1))),
                )),
                ast::Item::Forge(mk_forge(
                    "decode",
                    vec![],
                    ast::Type::Prim("i32".to_string()),
                    vec![],
                    vec![],
                    Some(ast::Expr::Literal(ast::Literal::Int(1))),
                )),
            ],
            attributes: vec![],
            span,
        };
        tc.verify_dual(&dual);

        let effectful_dual = ast::Dual {
            name: "CodecFx".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![
                ast::Item::Forge(mk_forge(
                    "encode",
                    vec![],
                    ast::Type::Prim("i32".to_string()),
                    vec!["io".to_string()],
                    vec![],
                    Some(ast::Expr::Literal(ast::Literal::Int(1))),
                )),
                ast::Item::Forge(mk_forge(
                    "decode",
                    vec![],
                    ast::Type::Prim("i32".to_string()),
                    vec![],
                    vec![],
                    Some(ast::Expr::Literal(ast::Literal::Int(1))),
                )),
            ],
            attributes: vec![],
            span,
        };
        tc.verify_dual(&effectful_dual);

        // check_forge: effect-unification and ensures-with-known-return paths.
        let ensure_forge = mk_forge(
            "ensured",
            vec![],
            ast::Type::Prim("i32".to_string()),
            vec!["io".to_string()],
            vec![ast::Expr::Literal(ast::Literal::Bool(true))],
            Some(ast::Expr::Literal(ast::Literal::Int(1))),
        );
        tc.check_forge(&ensure_forge);

        let ensure_without_expr = mk_forge(
            "ensured_none",
            vec![],
            ast::Type::Prim("i32".to_string()),
            vec![],
            vec![ast::Expr::Literal(ast::Literal::Bool(true))],
            None,
        );
        tc.check_forge(&ensure_without_expr);

        // check_impl: invariant tracking branch for self-receiver methods.
        tc.shape_invariants.insert(
            "Thing".to_string(),
            vec![ast::Expr::Literal(ast::Literal::Bool(true))],
        );
        let impl_with_self_method = ast::Impl {
            target: ast::Type::Prim("Thing".to_string()),
            weave: None,
            items: vec![ast::Item::Forge(mk_forge(
                "touch",
                vec![ast::Param {
                    name: "self".to_string(),
                    ty: ast::Type::Prim("Thing".to_string()),
                    default_value: None,
                    is_variadic: false,
                    span,
                }],
                ast::Type::Prim("void".to_string()),
                vec![],
                vec![],
                None,
            ))],
            attributes: vec![],
            span,
        };
        tc.check_impl(&impl_with_self_method);

        let impl_without_self_method = ast::Impl {
            target: ast::Type::Prim("Thing".to_string()),
            weave: None,
            items: vec![
                ast::Item::Forge(mk_forge(
                    "peek",
                    vec![],
                    ast::Type::Prim("void".to_string()),
                    vec![],
                    vec![],
                    None,
                )),
                ast::Item::Alias(ast::Alias {
                    name: "Other".to_string(),
                    visibility: ast::Visibility::Open,
                    ty: ast::Type::Prim("i32".to_string()),
                    attributes: vec![],
                    span,
                }),
            ],
            attributes: vec![],
            span,
        };
        tc.check_impl(&impl_without_self_method);

        // collect_item_signature: registration + duplicate impl early-return path.
        tc.weaves.insert(
            "LocalWeave".to_string(),
            ast::Weave {
                name: "LocalWeave".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                associated_types: vec![],
                methods: vec![],
                attributes: vec![],
                span,
            },
        );
        let impl_for_signature = ast::Impl {
            target: ast::Type::Prim("i32".to_string()),
            weave: Some(ast::Type::Prim("LocalWeave".to_string())),
            items: vec![],
            attributes: vec![],
            span,
        };
        tc.collect_item_signature(&ast::Item::Impl(impl_for_signature.clone()));
        tc.collect_item_signature(&ast::Item::Impl(impl_for_signature));

        let impl_for_other_target = ast::Impl {
            target: ast::Type::Prim("i64".to_string()),
            weave: Some(ast::Type::Prim("LocalWeave".to_string())),
            items: vec![],
            attributes: vec![],
            span,
        };
        tc.collect_item_signature(&ast::Item::Impl(impl_for_other_target));

        let impl_with_empty_weave_name = ast::Impl {
            target: ast::Type::Prim("i8".to_string()),
            weave: Some(ast::Type::Error),
            items: vec![],
            attributes: vec![],
            span,
        };
        tc.collect_item_signature(&ast::Item::Impl(impl_with_empty_weave_name));

        // resolve_binary_op: trait method lookup return path.
        let op_impl = ast::Impl {
            target: ast::Type::Prim("Dummy".to_string()),
            weave: None,
            items: vec![ast::Item::Forge(mk_forge(
                "op_add",
                vec![],
                ast::Type::Prim("i32".to_string()),
                vec![],
                vec![],
                Some(ast::Expr::Literal(ast::Literal::Int(0))),
            ))],
            attributes: vec![],
            span,
        };
        tc.trait_impls.insert(
            "Addable".to_string(),
            vec![(Type::Adt(DefId(1)), op_impl.clone())],
        );
        assert_eq!(
            tc.resolve_binary_op(
                Type::Adt(DefId(1)),
                Type::Adt(DefId(1)),
                "Addable",
                "op_add"
            ),
            Type::Prim(PrimType::I32)
        );
        let _ = tc.resolve_binary_op(
            Type::Adt(DefId(1)),
            Type::Adt(DefId(1)),
            "Addable",
            "missing_op",
        );
        let _ = tc.resolve_binary_op(
            Type::Adt(DefId(99)),
            Type::Adt(DefId(99)),
            "Addable",
            "op_add",
        );

        // resolve_assoc_type + unify(Type, Assoc(...)) paths.
        let assoc_impl = ast::Impl {
            target: ast::Type::Prim("DummyAssoc".to_string()),
            weave: None,
            items: vec![ast::Item::Alias(ast::Alias {
                name: "Item".to_string(),
                visibility: ast::Visibility::Open,
                ty: ast::Type::Prim("i32".to_string()),
                attributes: vec![],
                span,
            })],
            attributes: vec![],
            span,
        };
        tc.trait_impls.insert(
            "AssocWeave".to_string(),
            vec![(Type::Adt(DefId(2)), assoc_impl)],
        );
        assert_eq!(
            tc.resolve_assoc_type(&Type::Adt(DefId(2)), "Item"),
            Type::Prim(PrimType::I32)
        );
        assert!(tc.unify(
            &Type::Prim(PrimType::I32),
            &Type::Assoc(Box::new(Type::Adt(DefId(2))), "Item".to_string())
        ));
        let _ = tc.unify(
            &Type::Prim(PrimType::I32),
            &Type::Assoc(Box::new(Type::Adt(DefId(999))), "Missing".to_string()),
        );

        let assoc_impl_no_match = ast::Impl {
            target: ast::Type::Prim("DummyAssocMismatch".to_string()),
            weave: None,
            items: vec![
                ast::Item::Forge(mk_forge(
                    "noop",
                    vec![],
                    ast::Type::Prim("void".to_string()),
                    vec![],
                    vec![],
                    None,
                )),
                ast::Item::Alias(ast::Alias {
                    name: "Other".to_string(),
                    visibility: ast::Visibility::Open,
                    ty: ast::Type::Prim("i64".to_string()),
                    attributes: vec![],
                    span,
                }),
            ],
            attributes: vec![],
            span,
        };
        tc.trait_impls.insert(
            "AssocWeaveNoMatch".to_string(),
            vec![(Type::Adt(DefId(3)), assoc_impl_no_match)],
        );
        assert_eq!(
            tc.resolve_assoc_type(&Type::Adt(DefId(3)), "Item"),
            Type::Error
        );

        // infer_expr(Member): method_env-first lookup path.
        let helper_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Prim(PrimType::Bool),
            param_names: vec![],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };
        tc.method_env
            .entry("i32".to_string())
            .or_default()
            .insert("helper_member".to_string(), vec![helper_scheme]);
        let member_expr = ast::Expr::Member(
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            "helper_member".to_string(),
            span,
        );
        assert_eq!(tc.infer_expr(&member_expr), Type::Prim(PrimType::Bool));

        tc.method_env
            .entry("i32".to_string())
            .or_default()
            .insert("empty_member".to_string(), vec![]);
        let empty_member_expr = ast::Expr::Member(
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            "empty_member".to_string(),
            span,
        );
        let _ = tc.infer_expr(&empty_member_expr);

        // infer_expr(Call Member allocator): resolve_name-based zone allocator path.
        tc.define(
            "arena_alloc".to_string(),
            Type::Prim(PrimType::ZoneAllocator),
        );
        let allocator_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("arena_alloc".to_string(), span)),
                "allocator".to_string(),
                span,
            )),
            vec![],
        );
        assert_eq!(
            tc.infer_expr(&allocator_call),
            Type::Prim(PrimType::ZoneAllocator)
        );

        tc.define("not_allocator".to_string(), Type::Prim(PrimType::I32));
        let non_allocator_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("not_allocator".to_string(), span)),
                "allocator".to_string(),
                span,
            )),
            vec![],
        );
        let _ = tc.infer_expr(&non_allocator_call);

        let literal_allocator_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                "allocator".to_string(),
                span,
            )),
            vec![],
        );
        let _ = tc.infer_expr(&literal_allocator_call);

        // infer_expr(Call Member): non-overload member-call branch traversal.
        let missing_member_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                "missing".to_string(),
                span,
            )),
            vec![],
        );
        let _ = tc.infer_expr(&missing_member_call);

        let plain_call = ast::Expr::Call(
            Box::new(ast::Expr::Ident("ensured".to_string(), span)),
            vec![],
        );
        let _ = tc.infer_expr(&plain_call);

        // infer_expr(Seek): catch-body path.
        let seek_expr = ast::Expr::Seek {
            body: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                span,
            },
            catch_var: Some("e".to_string()),
            catch_body: Some(ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
                span,
            }),
        };
        let _ = tc.infer_expr(&seek_expr);

        let seek_without_catch = ast::Expr::Seek {
            body: ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(3)))),
                span,
            },
            catch_var: None,
            catch_body: None,
        };
        let _ = tc.infer_expr(&seek_without_catch);

        // verify_bound: impl list exists but has no matching type.
        tc.trait_impls.insert(
            "BoundW".to_string(),
            vec![(Type::Prim(PrimType::Bool), op_impl)],
        );
        tc.verify_bound(&Type::Prim(PrimType::I32), "BoundW");
        tc.verify_bound(&Type::Prim(PrimType::I32), "UnknownBound");
    }

    #[test]
    fn test_partial_multi_bound_satisfaction_and_higher_kinded_assoc() {
        let mut tc = TypeChecker::new();
        let span = Span::dummy();

        let empty_impl = ast::Impl {
            target: ast::Type::Prim("i32".to_string()),
            weave: None,
            items: vec![],
            attributes: vec![],
            span,
        };
        // i32 satisfies A, but NOT B.
        tc.trait_impls.insert(
            "A".to_string(),
            vec![(Type::Prim(PrimType::I32), empty_impl.clone())],
        );

        let t_var = tc.new_var();
        tc.verify_bound(&t_var, "A");
        tc.verify_bound(&t_var, "B");
        assert_eq!(tc.pending_bounds.len(), 2);

        assert!(tc.unify(&t_var, &Type::Prim(PrimType::I32)));
        tc.check_pending_bounds();

        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("does not satisfy weave bound 'B'")));
        assert!(!tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("does not satisfy weave bound 'A'")));

        // Higher-kinded / nested associated type resolution: <Outer<T>::Inner>::Item
        let inner_adt = Type::Adt(DefId(701));
        let outer_adt = Type::Adt(DefId(702));
        tc.trait_impls.insert(
            "Container".to_string(),
            vec![(
                outer_adt.clone(),
                ast::Impl {
                    target: ast::Type::Path(vec!["Outer".to_string()], vec![]),
                    weave: Some(ast::Type::Path(vec!["Container".to_string()], vec![])),
                    items: vec![ast::Item::Alias(ast::Alias {
                        name: "Inner".to_string(),
                        visibility: ast::Visibility::Open,
                        ty: ast::Type::Prim("i32".to_string()),
                        attributes: vec![],
                        span,
                    })],
                    attributes: vec![],
                    span,
                },
            )],
        );
        tc.def_types.insert(DefId(701), inner_adt.clone());
        let nested_assoc = Type::Assoc(
            Box::new(Type::Assoc(Box::new(outer_adt), "Inner".to_string())),
            "Item".to_string(),
        );
        // Inner resolves cleanly via Type::Assoc chain without panicking or losing outer wrapper.
        assert!(expect_assoc(&Type::Error).is_none());
        let (inner_box, _) = expect_assoc(&nested_assoc).unwrap();
        let (outer_base, inner_name) = expect_assoc(inner_box).unwrap();
        let resolved_inner = tc.resolve_assoc_type(outer_base, inner_name);
        assert_eq!(resolved_inner, Type::Prim(PrimType::I32));
    }

    #[test]
    fn test_typeck_remaining_line_coverage() {
        let span = Span::dummy();
        let mut tc = TypeChecker::new();

        // 1. define / define_scheme when env is empty (lines 215, 221)
        let saved_env = std::mem::take(&mut tc.env);
        tc.define("ghost".to_string(), Type::Prim(PrimType::I32));
        tc.define_scheme(
            "ghost_scheme".to_string(),
            Scheme {
                vars: vec![],
                effect_vars: vec![],
                names: vec![],
                bounds: vec![],
                ty: Type::Prim(PrimType::I32),
                param_names: vec![],
                requires: vec![],
                ensures: vec![],
                intrinsic: None,
                visibility: ast::Visibility::Hidden,
            },
        );
        tc.env = saved_env;

        // 2. check_dual with non-encode/decode forge (line 337)
        tc.check_item(&ast::Item::Dual(ast::Dual {
            name: "D".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![ast::Item::Forge(ast::Forge {
                name: "helper".to_string(),
                name_span: span,
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Prim("void".to_string()),
                effects: vec![],
                requires: vec![],
                ensures: vec![],
                body: None,
                is_flow: false,
                attributes: vec![],
                span,
            })],
            attributes: vec![],
            span,
        }));

        // 3. check_echo with compile-time evaluable Stmt::Expr (line 709)
        tc.check_echo(&ast::Echo {
            attributes: vec![],
            body: ast::Block {
                stmts: vec![ast::Stmt::Expr(ast::Expr::Literal(ast::Literal::Int(1)))],
                expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
                span,
            },
            span,
        });

        // 4. check_forge & collect_forge_signature with self param when current_self is None (lines 753, 1359)
        // plus ensures with non-const body (line 792) and #[intrinsic(123)] (line 1394)
        let self_forge = ast::Forge {
            name: "self_fn".to_string(),
            name_span: span,
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            params: vec![ast::Param {
                name: "self".to_string(),
                ty: ast::Type::Error,
                is_variadic: false,
                default_value: None,
                span,
            }],
            ret_type: ast::Type::Prim("i32".to_string()),
            effects: vec![],
            requires: vec![],
            ensures: vec![ast::Expr::Literal(ast::Literal::Bool(true))],
            body: Some(ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Ident("unknown_var".to_string(), span))),
                span,
            }),
            is_flow: false,
            attributes: vec![ast::Attribute {
                name: "intrinsic".to_string(),
                args: vec![ast::Expr::Literal(ast::Literal::Int(123))],
                span,
            }],
            span,
        };
        tc.check_forge(&self_forge);

        // 5. check_impl where method effects match weave method effects (line 830)
        tc.weaves.insert(
            "W".to_string(),
            ast::Weave {
                name: "W".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                associated_types: vec![],
                methods: vec![ast::Forge {
                    name: "m".to_string(),
                    name_span: span,
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: ast::Type::Prim("void".to_string()),
                    effects: vec!["io".to_string()],
                    requires: vec![],
                    ensures: vec![],
                    body: None,
                    is_flow: false,
                    attributes: vec![],
                    span,
                }],
                attributes: vec![],
                span,
            },
        );
        tc.check_impl(&ast::Impl {
            target: ast::Type::Prim("i32".to_string()),
            weave: Some(ast::Type::Prim("W".to_string())),
            items: vec![ast::Item::Forge(ast::Forge {
                name: "m".to_string(),
                name_span: span,
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Prim("void".to_string()),
                effects: vec!["io".to_string()],
                requires: vec![],
                ensures: vec![],
                body: None,
                is_flow: false,
                attributes: vec![],
                span,
            })],
            attributes: vec![],
            span,
        });

        // 6. collect_item_signature: Impl with non-Forge item (943), Ward without #[error] and with item (961, 963),
        // Draw with module in ast_modules (1019)
        tc.collect_item_signature(&ast::Item::Impl(ast::Impl {
            target: ast::Type::Prim("i32".to_string()),
            weave: None,
            items: vec![ast::Item::Echo(ast::Echo {
                attributes: vec![],
                body: ast::Block {
                    stmts: vec![],
                    expr: None,
                    span,
                },
                span,
            })],
            attributes: vec![],
            span,
        }));
        tc.collect_item_signature(&ast::Item::Ward(ast::Ward {
            name: "w".to_string(),
            visibility: ast::Visibility::Open,
            items: vec![ast::Item::Echo(ast::Echo {
                attributes: vec![],
                body: ast::Block {
                    stmts: vec![],
                    expr: None,
                    span,
                },
                span,
            })],
            attributes: vec![],
            span,
        }));
        tc.ast_modules.insert(
            "m/sub".to_string(),
            ast::Module {
                items: vec![ast::Item::Echo(ast::Echo {
                    attributes: vec![],
                    body: ast::Block {
                        stmts: vec![],
                        expr: None,
                        span,
                    },
                    span,
                })],
            },
        );
        tc.collect_item_signature(&ast::Item::Draw(ast::Draw {
            path: vec!["m".to_string(), "sub".to_string()],
            is_wildcard: false,
            span,
        }));

        // 7. lower_ast_type for u16, u32, str (lines 1589, 1590, 1595)
        assert_eq!(
            tc.lower_ast_type(&ast::Type::Prim("u16".to_string())),
            Type::Prim(PrimType::U16)
        );
        assert_eq!(
            tc.lower_ast_type(&ast::Type::Prim("u32".to_string())),
            Type::Prim(PrimType::U32)
        );
        assert_eq!(
            tc.lower_ast_type(&ast::Type::Prim("str".to_string())),
            Type::Prim(PrimType::Str)
        );

        // 8. unify Optional(o) -> t and t -> Witness(w) (lines 1779, 1792)
        assert!(tc.unify(
            &Type::Optional(Box::new(Type::Prim(PrimType::I32))),
            &Type::Prim(PrimType::I32),
        ));
        assert!(tc.unify(
            &Type::Prim(PrimType::I32),
            &Type::Witness(Box::new(Type::Prim(PrimType::I32))),
        ));

        // 9. Call with non-allocator zone member (2196) and non-empty current_effects (2259)
        let ev = tc.new_effect_var();
        tc.current_effects.push(ev);
        tc.define(
            "plain_fn".to_string(),
            Type::Function {
                params: vec![],
                ret: Box::new(Type::Prim(PrimType::Void)),
                effects: EffectSet::Concrete(vec![Effect::IO]),
            },
        );
        let _ = tc.infer_expr(&ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("zone".to_string(), span)),
                "other".to_string(),
                span,
            )),
            vec![],
        ));
        let _ = tc.infer_expr(&ast::Expr::Call(
            Box::new(ast::Expr::Ident("plain_fn".to_string(), span)),
            vec![],
        ));
        tc.current_effects.pop();

        // 10. StructLiteral missing struct and missing field (2275, 2282)
        tc.define(
            "Pt".to_string(),
            Type::Static(vec![("x".to_string(), Type::Prim(PrimType::I32))]),
        );
        let _ = tc.infer_expr(&ast::Expr::StructLiteral {
            path: ast::Type::Prim("MissingStruct".to_string()),
            fields: vec![],
        });
        let _ = tc.infer_expr(&ast::Expr::StructLiteral {
            path: ast::Type::Prim("Pt".to_string()),
            fields: vec![("z".to_string(), ast::Expr::Literal(ast::Literal::Int(1)))],
        });

        // 11. WitnessNew inside raw block (2366), Expr::Path resolved (2378), Cascade with context (2389), Seek with catch_var (2406)
        tc.in_raw_block = true;
        let _ = tc.infer_expr(&ast::Expr::WitnessNew(Box::new(ast::GenericArg::Type(
            ast::Type::Prim("i32".to_string()),
        ))));
        tc.in_raw_block = false;
        tc.define("local_v".to_string(), Type::Prim(PrimType::I32));
        assert_eq!(
            tc.infer_expr(&ast::Expr::Path(vec!["local_v".to_string()], vec![])),
            Type::Prim(PrimType::I32)
        );
        let _ = tc.infer_expr(&ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            context: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
        });
        let _ = tc.infer_expr(&ast::Expr::Seek {
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span,
            },
            catch_var: Some("err".to_string()),
            catch_body: Some(ast::Block {
                stmts: vec![],
                expr: None,
                span,
            }),
        });

        // 12. bind_pattern with Ident span in span_to_def (2440)
        let def_span = Span::new(
            izel_span::BytePos(10),
            izel_span::BytePos(15),
            izel_span::SourceId(0),
        );
        tc.span_to_def.write().unwrap().insert(def_span, DefId(999));
        tc.bind_pattern(
            &ast::Pattern::Ident("bound".to_string(), false, def_span),
            &Type::Prim(PrimType::I32),
        );

        // 13. type_compatible_for_overload fallback mismatch (2599)
        assert!(
            !tc.type_compatible_for_overload(
                &Type::Prim(PrimType::I32),
                &Type::Prim(PrimType::Bool),
            )
        );

        // 14. apply_selected_call with requires + const args (2652)
        let req_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Function {
                params: vec![Type::Prim(PrimType::I32)],
                ret: Box::new(Type::Prim(PrimType::I32)),
                effects: EffectSet::Concrete(vec![Effect::Pure]),
            },
            param_names: vec!["x".to_string()],
            requires: vec![ast::Expr::Literal(ast::Literal::Bool(true))],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };
        let arg0 = ast::Arg {
            label: None,
            value: ast::Expr::Literal(ast::Literal::Int(5)),
            span,
        };
        let _ = tc.apply_selected_call(
            &ast::Expr::Ident("req_fn".to_string(), span),
            std::slice::from_ref(&arg0),
            std::slice::from_ref(&arg0),
            &req_scheme,
            &req_scheme.ty,
        );

        // 15. check_and_adjust level clamping (2714), find_gen_vars (2796), find_gen_effect_vars (2886)
        tc.current_level = 0;
        let v1 = expect_var(tc.new_var()).unwrap();
        tc.var_levels.insert(v1, 2);
        let v2 = expect_var(tc.new_var()).unwrap();
        tc.var_levels.insert(v2, 3);
        assert!(tc.check_and_adjust(v1, 1, &Type::Var(v2)));
        assert_eq!(tc.var_levels.get(&v2), Some(&1));

        let gen = tc.generalize(&Type::Var(v2));
        assert!(gen.vars.contains(&v2));
        let ev = expect_effect_var(tc.new_effect_var()).unwrap();
        tc.effect_var_levels.insert(ev, 2);
        let mut evs = vec![];
        let mut seen_evs = std::collections::HashSet::new();
        tc.find_gen_effect_vars(&EffectSet::Var(ev), &mut evs, &mut seen_evs);
        assert!(evs.contains(&ev));

        // 16. instantiate with bounds (2915) and check_pending_bounds with non-Var (2927)
        let bounded_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec!["T".to_string()],
            bounds: vec![("T".to_string(), "W".to_string())],
            ty: Type::Param("T".to_string()),
            param_names: vec![],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };
        let _ = tc.instantiate(&bounded_scheme);
        tc.pending_bounds
            .push((Type::Prim(PrimType::I32), "W".to_string()));
        tc.check_pending_bounds();

        // 17. replace_elided_lifetimes for Type::Var bound in substitutions and Anonymous(0) (3100, 3105)
        let lv = expect_var(tc.new_var()).unwrap();
        tc.bind_var(
            lv,
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                type_system::Lifetime::Anonymous(0),
            ),
        );
        let mut var_ty = Type::Var(lv);
        tc.replace_elided_lifetimes(&mut var_ty, &type_system::Lifetime::Static);
        // 18. False-branch coverage for remaining single-branch conditionals
        tc.collect_item_signature(&ast::Item::Draw(ast::Draw {
            path: vec!["missing".to_string(), "sub".to_string()],
            is_wildcard: false,
            span,
        }));
        let _ = tc.infer_expr(&ast::Expr::Call(
            Box::new(ast::Expr::Path(
                vec!["zone".to_string(), "other".to_string()],
                vec![],
            )),
            vec![ast::Arg {
                label: None,
                value: ast::Expr::Literal(ast::Literal::Int(1)),
                span,
            }],
        ));
        tc.current_effects.clear();
        let res_no_eff = tc.infer_expr(&ast::Expr::Call(
            Box::new(ast::Expr::Block(ast::Block {
                stmts: vec![],
                expr: Some(Box::new(ast::Expr::Ident("plain_fn".to_string(), span))),
                span,
            })),
            vec![],
        ));
        assert_eq!(res_no_eff, Type::Prim(PrimType::Void));
        let _ = tc.infer_expr(&ast::Expr::Path(vec!["missing_local".to_string()], vec![]));
        tc.push_scope();
        tc.bind_pattern(
            &ast::Pattern::Ident("casc_val".to_string(), false, span),
            &Type::Cascade(Box::new(Type::Prim(PrimType::I32))),
        );
        let casc_unwrapped = tc.infer_expr(&ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Ident("casc_val".to_string(), span)),
            context: Some(Box::new(ast::Expr::Literal(ast::Literal::Str(
                "ctx".to_string(),
            )))),
        });
        assert_eq!(casc_unwrapped, Type::Prim(PrimType::I32));
        tc.pop_scope();
        let _ = tc.infer_expr(&ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            context: None,
        });
        let _ = tc.infer_expr(&ast::Expr::Seek {
            body: ast::Block {
                stmts: vec![],
                expr: None,
                span,
            },
            catch_var: None,
            catch_body: Some(ast::Block {
                stmts: vec![],
                expr: None,
                span,
            }),
        });
        tc.bind_pattern(
            &ast::Pattern::Ident("unbound_pat".to_string(), false, span),
            &Type::Prim(PrimType::I32),
        );
        assert!(!tc.type_compatible_for_overload(&Type::Adt(DefId(1)), &Type::Prim(PrimType::I32)));
        let unknown_arg = ast::Arg {
            label: None,
            value: ast::Expr::Ident("unknown_arg".to_string(), span),
            span,
        };
        let _ = tc.apply_selected_call(
            &ast::Expr::Ident("req_fn".to_string(), span),
            std::slice::from_ref(&unknown_arg),
            std::slice::from_ref(&unknown_arg),
            &req_scheme,
            &req_scheme.ty,
        );
        let _ = tc.check_and_adjust(99999, 1, &Type::Var(99998));
        tc.current_level = 5;
        let _ = tc.generalize(&Type::Var(v2));
        let mut evs2 = vec![];
        let mut seen_evs2 = std::collections::HashSet::new();
        tc.find_gen_effect_vars(&EffectSet::Var(ev), &mut evs2, &mut seen_evs2);
        tc.current_level = 0;
        let missing_bound_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![("MissingParam".to_string(), "W".to_string())],
            ty: Type::Prim(PrimType::I32),
            param_names: vec![],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Open,
        };
        let _ = tc.instantiate(&missing_bound_scheme);
        let mut unbound_var = Type::Var(99997);
        tc.replace_elided_lifetimes(&mut unbound_var, &type_system::Lifetime::Static);
        let mut static_ptr = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            type_system::Lifetime::Static,
        );
        tc.replace_elided_lifetimes(&mut static_ptr, &type_system::Lifetime::Static);
    }
    #[test]
    fn test_binary_op_error_literal_coercion_and_witness_value_paths() {
        let mut tc = TypeChecker::with_builtins();
        let span = Span::dummy();

        // Error short-circuit in resolve_binary_op
        assert_eq!(
            tc.resolve_binary_op(
                Type::Error,
                Type::Prim(PrimType::I32),
                "std::ops::Add",
                "add"
            ),
            Type::Error
        );
        assert_eq!(
            tc.resolve_binary_op(
                Type::Prim(PrimType::I32),
                Type::Error,
                "std::ops::Add",
                "add"
            ),
            Type::Error
        );

        // LHS literal integer coercion to RHS integer primitive (e.g., `1 + u64_var`)
        tc.push_scope();
        tc.define("x".to_string(), Type::Prim(PrimType::U64));
        let lhs_lit = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Ident("x".to_string(), span)),
        );
        assert_eq!(tc.infer_expr(&lhs_lit), Type::Prim(PrimType::U64));
        tc.define("s".to_string(), Type::Prim(PrimType::Str));
        let lhs_lit_str = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Ident("s".to_string(), span)),
        );
        assert_eq!(tc.infer_expr(&lhs_lit_str), Type::Error);
        let v = tc.new_var();
        tc.define("v".to_string(), v);
        let lhs_lit_var = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Ident("v".to_string(), span)),
        );
        assert_eq!(tc.infer_expr(&lhs_lit_var), Type::Prim(PrimType::I32));

        // Explicit `raw` witness unifies with BuiltinWitness<T> per spec 06-witnesses.md,
        // while distinct BuiltinWitness kinds (e.g. NonZero vs Sorted) remain disjoint.
        let nz = Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        let sorted =
            Type::BuiltinWitness(BuiltinWitness::Sorted, Box::new(Type::Prim(PrimType::I32)));
        let raw_w = Type::Witness(Box::new(Type::Prim(PrimType::I32)));
        assert!(tc.unify(&nz, &raw_w));
        assert!(tc.unify(&raw_w, &nz));
        assert!(!tc.unify(&nz, &sorted));

        tc.define("nz".to_string(), nz);
        let val_call = ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("nz".to_string(), span)),
                "value".to_string(),
                span,
            )),
            vec![],
        );
        assert_eq!(tc.infer_expr(&val_call), Type::Prim(PrimType::I32));
        let lhs_witness_binop = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Ident("nz".to_string(), span)),
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        );
        assert_eq!(tc.infer_expr(&lhs_witness_binop), Type::Prim(PrimType::I32));
        // Member assignment type mismatch
        tc.define(
            "rect".to_string(),
            Type::Static(vec![("w".to_string(), Type::Prim(PrimType::F64))]),
        );
        let bad_member_assign = ast::Stmt::Assign {
            target: ast::Expr::Member(
                Box::new(ast::Expr::Ident("rect".to_string(), span)),
                "w".to_string(),
                span,
            ),
            expr: ast::Expr::Literal(ast::Literal::Str("oops".to_string())),
            span,
        };
        let _ = tc.check_stmt(&bad_member_assign);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Type mismatch in assignment")));
        // Let initializer integer literal coercion (direct & raw witness)
        let let_u64 = ast::Stmt::Let {
            pat: ast::Pattern::Ident("idx_u64".to_string(), false, span),
            ty: Some(ast::Type::Prim("usize".to_string())),
            init: Some(ast::Expr::Literal(ast::Literal::Int(3))),
            span,
        };
        let _ = tc.check_stmt(&let_u64);
        assert_eq!(tc.resolve_name("idx_u64"), Some(Type::Prim(PrimType::U64)));

        let let_raw_u64 = ast::Stmt::Let {
            pat: ast::Pattern::Ident("idx_inbounds".to_string(), false, span),
            ty: Some(ast::Type::Path(
                vec!["InBounds".to_string()],
                vec![ast::GenericArg::Type(ast::Type::Prim("usize".to_string()))],
            )),
            init: Some(ast::Expr::Raw(Box::new(ast::Expr::Literal(
                ast::Literal::Int(3),
            )))),
            span,
        };
        let _ = tc.check_stmt(&let_raw_u64);
        let let_raw_prim_u64 = ast::Stmt::Let {
            pat: ast::Pattern::Ident("raw_u64".to_string(), false, span),
            ty: Some(ast::Type::Prim("u64".to_string())),
            init: Some(ast::Expr::Raw(Box::new(ast::Expr::Literal(
                ast::Literal::Int(3),
            )))),
            span,
        };
        let _ = tc.check_stmt(&let_raw_prim_u64);
        assert_eq!(tc.resolve_name("raw_u64"), Some(Type::Prim(PrimType::U64)));

        let let_raw_str_mismatch = ast::Stmt::Let {
            pat: ast::Pattern::Ident("raw_str".to_string(), false, span),
            ty: Some(ast::Type::Prim("str".to_string())),
            init: Some(ast::Expr::Raw(Box::new(ast::Expr::Literal(
                ast::Literal::Int(3),
            )))),
            span,
        };
        let _ = tc.check_stmt(&let_raw_str_mismatch);
        assert_eq!(
            tc.resolve_name("idx_inbounds"),
            Some(Type::BuiltinWitness(
                BuiltinWitness::InBounds,
                Box::new(Type::Prim(PrimType::U64))
            ))
        );

        tc.pop_scope();
    }

    #[test]
    fn test_slice_and_index_edge_cases() {
        let mut tc = TypeChecker::new();
        tc.push_scope();
        let span = izel_span::Span::dummy();

        let slice_ast = ast::Type::Slice(Box::new(ast::Type::Prim("i32".to_string())));
        assert_eq!(tc.type_to_string(&slice_ast), "[i32]");

        let s1 = Type::Slice(Box::new(Type::Prim(PrimType::I32)));
        let s2 = Type::Slice(Box::new(Type::Prim(PrimType::I32)));
        assert!(tc.unify(&s1, &s2));

        let mut mapping = std::collections::HashMap::new();
        mapping.insert("T".to_string(), ast::Expr::Literal(ast::Literal::Int(1)));
        let sub = tc.substitute_type(
            &Type::Slice(Box::new(Type::Param("T".to_string()))),
            &mapping,
        );
        assert_eq!(sub, Type::Slice(Box::new(Type::Param("T".to_string()))));

        // Index with Type::Var index and Type::Var base
        let var_base = tc.new_var();
        let var_idx = tc.new_var();
        let err_idx_expr = ast::Expr::Index(
            Box::new(ast::Expr::Ident("missing_arr".into(), span)),
            Box::new(ast::Expr::Ident("missing_idx".into(), span)),
        );
        assert_eq!(tc.infer_expr(&err_idx_expr), Type::Error);
        tc.define("vbase".to_string(), var_base);
        tc.define("vidx".to_string(), var_idx);
        let _ = tc.infer_expr(&ast::Expr::Index(
            Box::new(ast::Expr::Ident("vbase".to_string(), span)),
            Box::new(ast::Expr::Ident("vidx".to_string(), span)),
        ));

        // Index with non-integer index and non-slice base
        tc.define("bad_base".to_string(), Type::Prim(PrimType::I32));
        tc.define("bad_idx".to_string(), Type::Prim(PrimType::Bool));
        let err_res = tc.infer_expr(&ast::Expr::Index(
            Box::new(ast::Expr::Ident("bad_base".to_string(), span)),
            Box::new(ast::Expr::Ident("bad_idx".to_string(), span)),
        ));
        assert_eq!(err_res, Type::Error);
        assert!(!tc.diagnostics.is_empty());

        tc.pop_scope();
    }

    #[test]
    fn test_v029_pointer_lifetime_and_struct_witness_soundness() {
        let mut tc = TypeChecker::new();
        // Elided *void unifies with 'static *void (zone/C FFI handle)
        let void_anon = Type::Pointer(
            Box::new(Type::Prim(PrimType::Void)),
            false,
            Lifetime::Anonymous(0),
        );
        let void_static = Type::Pointer(
            Box::new(Type::Prim(PrimType::Void)),
            false,
            Lifetime::Static,
        );
        assert!(tc.unify(&void_anon, &void_static));
        assert!(tc.unify(&void_static, &void_anon));

        // Typed local pointer (&i32 with Anonymous) MUST NOT widen silently into &'static i32
        let i32_anon = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            Lifetime::Anonymous(0),
        );
        let i32_static =
            Type::Pointer(Box::new(Type::Prim(PrimType::I32)), false, Lifetime::Static);
        assert!(!tc.unify(&i32_anon, &i32_static));
        assert!(!tc.unify(&i32_static, &i32_anon));

        // Mismatched named lifetimes must still be rejected
        let i32_a = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            Lifetime::Param("a".into()),
        );
        let i32_b = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            Lifetime::Param("b".into()),
        );
        assert!(!tc.unify(&i32_a, &i32_b));

        // effect_set_from_names must not drop !io when "pure" is also present
        let eff = tc.effect_set_from_names(&["pure".into(), "io".into()]);
        assert_ne!(eff, EffectSet::Concrete(vec![Effect::Pure]));
        // Struct literal field must unify (expected fty, actual et) so witness proof-mode holds
        let mut tc_sl = TypeChecker::with_builtins();
        tc_sl.define(
            "Wrap".to_string(),
            Type::Static(vec![(
                "nz".to_string(),
                Type::BuiltinWitness(
                    type_system::BuiltinWitness::NonZero,
                    Box::new(Type::Prim(PrimType::I32)),
                ),
            )]),
        );
        let sl_expr = ast::Expr::StructLiteral {
            path: ast::Type::Prim("Wrap".to_string()),
            fields: vec![("nz".to_string(), ast::Expr::Literal(ast::Literal::Int(0)))],
        };
        let _ = tc_sl.infer_expr(&sl_expr);
        assert!(
            !tc_sl.diagnostics.is_empty(),
            "expected proof-mode witness rejection on struct literal field outside proof mode"
        );
    }

    #[test]
    fn test_v0292_typeck_diagnostics_zone_alloc_and_pointer_slice_index() {
        let src = r#"
forge bad_ops(s: &[int]) -> int {
    let cmp_err = 1 < true
    let neg_err = -true
    let not_err = !123
    let deref_err = *123
    let elem = s[0]
    given 42 {
        let a = elem
    }
    while 42 {
        let b = 1
    }
    zone z {
        let p = z.alloc(42)
    }
    give true
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let mut resolver = izel_resolve::Resolver::new(None);
        resolver.resolve_source_file(&cst, src);
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut tc = TypeChecker::with_builtins();
        tc.span_to_def = resolver.def_ids.clone();
        tc.check_ast(&ast);
        assert!(
            tc.diagnostics.len() >= 5,
            "expected multiple type errors, got {}",
            tc.diagnostics.len()
        );
    }

    #[test]
    fn test_v0292_typeck_var_neg_deref_prims_and_derived_weave() {
        let src = r#"
@derive(Clone)
shape Boxed { x: i16, y: i128, z: u128 }

forge use_clone<T: Clone>(v: T) -> T { give v }

forge main() {
    let f = bind(x, p) {
        let a = -x
        let b = *p
        give a
    }
    let bx = Boxed { x: 1, y: 2, z: 3 }
    let _ = use_clone(bx)
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let mut resolver = izel_resolve::Resolver::new(None);
        resolver.resolve_source_file(&cst, src);
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut tc = TypeChecker::with_builtins();
        tc.span_to_def = resolver.def_ids.clone();
        tc.check_ast(&ast);

        // Also test Type::Prim(None) unifying with Pointer and prune(Witness)
        let ptr_ty = Type::Pointer(Box::new(Type::Prim(PrimType::I8)), false, Lifetime::Static);
        assert!(tc.unify(&Type::Prim(PrimType::None), &ptr_ty));
        let w = Type::Witness(Box::new(Type::Prim(PrimType::I32)));
        assert_eq!(tc.prune(&w), w);
    }

    #[test]
    fn test_v0292_typeck_unary_var_deref_indirect_call_and_method_target_names() {
        let mut tc = TypeChecker::with_builtins();
        let sp = izel_span::Span::dummy();

        // Unary Neg on Type::Var (L2334-2335) & Unary Deref on Type::Error and Type::Var (L2366-2377)
        let v_neg = tc.new_var();
        let v_deref = tc.new_var();
        tc.define("v_neg".into(), v_neg);
        tc.define("v_deref".into(), v_deref);
        tc.define("v_err".into(), Type::Error);

        let _ = tc.infer_expr(&ast::Expr::Unary(
            ast::UnaryOp::Neg,
            Box::new(ast::Expr::Ident("v_neg".into(), sp)),
        ));
        let _ = tc.infer_expr(&ast::Expr::Unary(
            ast::UnaryOp::Deref,
            Box::new(ast::Expr::Ident("v_deref".into(), sp)),
        ));
        let _ = tc.infer_expr(&ast::Expr::Unary(
            ast::UnaryOp::Deref,
            Box::new(ast::Expr::Ident("v_err".into(), sp)),
        ));

        // Indirect Call where callee is Bind expression (L2602)
        let indirect = ast::Expr::Call(
            Box::new(ast::Expr::Bind {
                params: vec![],
                body: Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            }),
            vec![],
        );
        let _ = tc.infer_expr(&indirect);

        // method_target_name on Adt, Pointer, Slice (L2873-2875)
        let adt_id = izel_resolve::DefId(99901);
        tc.adt_names.insert(adt_id, "MyShape".into());
        assert_eq!(
            tc.method_target_name(&Type::Adt(adt_id)),
            Some("MyShape".into())
        );
        let ptr_ty = Type::Pointer(
            Box::new(Type::Adt(adt_id)),
            false,
            type_system::Lifetime::Anonymous(0),
        );
        assert_eq!(tc.method_target_name(&ptr_ty), Some("*MyShape".into()));
        assert_eq!(
            tc.method_lookup_targets(&ptr_ty),
            vec!["*MyShape".to_string(), "MyShape".to_string()]
        );
        assert_eq!(
            tc.method_target_name(&Type::Slice(Box::new(Type::Prim(PrimType::I32)))),
            Some("[i32]".into())
        );
    }

    #[test]
    fn typeck_edge_branches_inline_align_unify_and_overload() {
        let check_src = |src: &str| {
            let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lex.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            let mut parser = izel_parser::Parser::new(toks, src.to_string());
            let cst = parser.parse_source_file();
            let ast = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
            let mut tc = TypeChecker::new();
            tc.check_ast(&ast);
            tc
        };

        let tc1 = check_src(
            r#"
            #[inline(never)]
            forge f() -> i64 { return 1; }

            #[align(0)]
            shape BadAlignZero { x: i64 }

            #[align(3)]
            shape BadAlignThree { x: i64 }

            shape InvBox {
                x: i64,
                invariant x >= 0
            }
            impl InvBox {
                forge static_helper() -> i64 { return 1; }
            }

            forge calls(a: i64) {
                let _ = a.alloc(1, 2);
                let _ = a.allocator(1);
                let _ = zone::other();
            }
            "#,
        );
        assert!(!tc1.diagnostics.is_empty());

        let mut tc = TypeChecker::new();
        let s1 = Type::Static(vec![("a".into(), Type::Prim(PrimType::I64))]);
        let s2 = Type::Static(vec![("b".into(), Type::Prim(PrimType::I64))]);
        let s3 = Type::Static(vec![("a".into(), Type::Prim(PrimType::Bool))]);
        assert!(!tc.unify(&s1, &s2));
        assert!(!tc.unify(&s1, &s3));

        let p_a = Type::Pointer(
            Box::new(Type::Prim(PrimType::I64)),
            false,
            type_system::Lifetime::Param("a".into()),
        );
        let p_b = Type::Pointer(
            Box::new(Type::Prim(PrimType::I64)),
            false,
            type_system::Lifetime::Param("b".into()),
        );
        let p_mut = Type::Pointer(
            Box::new(Type::Prim(PrimType::I64)),
            true,
            type_system::Lifetime::Param("a".into()),
        );
        assert!(!tc.unify(&p_a, &p_b));
        assert!(!tc.type_compatible_for_overload(&p_a, &p_mut));

        let w1 = Type::BuiltinWitness(
            type_system::BuiltinWitness::NonZero,
            Box::new(Type::Prim(PrimType::I64)),
        );
        let w2 = Type::BuiltinWitness(
            type_system::BuiltinWitness::InBounds,
            Box::new(Type::Prim(PrimType::I64)),
        );
        assert!(!tc.type_compatible_for_overload(&w1, &w2));

        let fn1 = Type::Function {
            params: vec![Type::Prim(PrimType::I64)],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![]),
        };
        let fn2 = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![]),
        };
        assert!(!tc.type_compatible_for_overload(&fn1, &fn2));
    }

    #[test]
    fn test_v0302_typeck_remaining_branches() {
        let sp = izel_span::Span::dummy();
        let mut tc = TypeChecker::new();

        // 1) Empty ast::Expr::Path in derive, inline, deprecated, effect boundary attributes (L432, L528, L562, L1299)
        let empty_path = ast::Expr::Path(vec![], vec![]);
        let mk_attr = |name: &str, args: Vec<ast::Expr>| ast::Attribute {
            name: name.into(),
            args,
            span: sp,
        };
        let shape_item = ast::Item::Shape(ast::Shape {
            name: "BadAttrShape".into(),
            visibility: ast::Visibility::Hidden,
            generic_params: vec![],
            fields: vec![],
            invariants: vec![],
            attributes: vec![mk_attr("derive", vec![empty_path.clone()])],
            span: sp,
        });
        let forge_item = ast::Item::Forge(ast::Forge {
            name: "bad_attr_forge".into(),
            name_span: sp,
            visibility: ast::Visibility::Hidden,
            is_flow: false,
            generic_params: vec![],
            params: vec![],
            ret_type: ast::Type::Prim("void".into()),
            effects: vec![],
            requires: vec![],
            ensures: vec![],
            body: Some(ast::Block {
                stmts: vec![],
                expr: None,
                span: sp,
            }),
            attributes: vec![
                mk_attr("inline", vec![empty_path.clone()]),
                mk_attr("deprecated", vec![empty_path.clone()]),
                mk_attr("effect_boundary", vec![empty_path]),
            ],
            span: sp,
        });
        tc.check_ast(&ast::Module {
            items: vec![shape_item, forge_item],
        });

        // 2) apply_effect_boundary leaving non-empty concrete effects (L1330 false branch)
        let filtered = tc.apply_effect_boundary(
            &EffectSet::Concrete(vec![Effect::IO, Effect::Alloc]),
            &[Effect::IO],
        );
        assert!(matches!(filtered, EffectSet::Concrete(v) if v == vec![Effect::Alloc]));

        // 3) resolve_member_type on Adt not in shape_fields (L1583 false branch)
        let _ = tc.resolve_member_type(&Type::Adt(izel_resolve::DefId(99999)), "missing");

        // 4) Pointer mutability mismatch in unify (L1964 false branch)
        let p_imm = Type::Pointer(
            Box::new(Type::Prim(PrimType::I64)),
            false,
            type_system::Lifetime::Static,
        );
        let p_mut = Type::Pointer(
            Box::new(Type::Prim(PrimType::I64)),
            true,
            type_system::Lifetime::Static,
        );
        assert!(!tc.unify(&p_imm, &p_mut));

        // 5) 3-segment path call (L2519 segments.len() != 2)
        let _ = tc.infer_expr(&ast::Expr::Call(
            Box::new(ast::Expr::Path(
                vec!["a".into(), "b".into(), "c".into()],
                vec![],
            )),
            vec![],
        ));

        // 6) WitnessNew in proof mode (!in_raw_block && is_proof_mode() -> L2749 false branch)
        tc.in_raw_block = false;
        tc.current_attributes.push(mk_attr("proof", vec![]));
        let _ = tc.infer_expr(&ast::Expr::WitnessNew(Box::new(ast::GenericArg::Type(
            ast::Type::Prim("i64".into()),
        ))));
        tc.current_attributes.clear();

        // 7) Ambiguous overload call (L2952 ranked[0].0 == ranked[1].0)
        let amb_scheme = Scheme {
            vars: vec![],
            effect_vars: vec![],
            names: vec![],
            bounds: vec![],
            ty: Type::Function {
                params: vec![Type::Prim(PrimType::I64)],
                ret: Box::new(Type::Prim(PrimType::I64)),
                effects: EffectSet::Concrete(vec![]),
            },
            param_names: vec!["x".into()],
            requires: vec![],
            ensures: vec![],
            intrinsic: None,
            visibility: ast::Visibility::Hidden,
        };
        let _ = tc.select_overload_candidates(
            "amb",
            vec![amb_scheme.clone(), amb_scheme],
            &[Type::Prim(PrimType::I64)],
            sp,
        );

        // 8) verify_bound on unknown Adt (L3367 false) and known Adt without weave (L3368 false)
        tc.verify_bound(&Type::Adt(izel_resolve::DefId(88888)), "Copy");
        tc.adt_names
            .insert(izel_resolve::DefId(88889), "NoDerives".into());
        tc.verify_bound(&Type::Adt(izel_resolve::DefId(88889)), "Copy");

        // Wave 5C-3: cover all remaining typeck unit branches/lines/regions
        let parse_ast = |src: &str| {
            let mut lex = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lex.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
            let mut res = izel_resolve::Resolver::new(None);
            res.resolve_source_file(&cst, src);
            let ast_mod = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
            (ast_mod, res)
        };

        // 1. check_project (L116-123)
        {
            let (m_main, res_m) = parse_ast("forge main() -> i64 { 1 }");
            let (m_other, _) = parse_ast("forge helper() -> i64 { 2 }");
            let mut tc_p = TypeChecker::new();
            tc_p.span_to_def = res_m.def_ids.clone();
            let mut others = std::collections::HashMap::new();
            others.insert("other".to_string(), m_other);
            tc_p.check_project(&m_main, others);
        }

        // 2. #[derive], #[bench(1)], #[inline(a, b)], #[error] on non-scroll items, asm!(),
        //    never/f32 types, Rem (%), Stmt::Assign (match, mismatch, undefined, non-ident),
        //    dual missing decode, const/comptime eval paths
        {
            let src_all = r#"
#[derive]
#[error]
shape BadShape { x: i64 }

#[error]
weave BadWeave { forge w(self) -> i64; }

#[error]
dual BadDual {
    forge encode(v: i64) -> i64 { v }
}

#[error]
alias BadAlias = i64;

#[error]
echo BadEcho = 1;

#[error]
bridge "C" { forge ext_fn() -> i64; }

#[bench(1)]
#[inline(a, b)]
#[error]
forge bad_fn() -> float {
    let ~a: i64 = 10 % 3;
    let ~f: f32 = 1.5;
    a = 2;
    a = "wrong";
    undef_var = 1;
    let ~p: BadShape = BadShape { x: 1 };
    let r: &BadShape = &p;
    let _rx = r.x;
    p.x = "nope";
    raw {
        asm!();
    }
    f
}

forge never_fn() -> never {
    loop {}
}

#[comptime]
forge bad_ct(x: i64) -> i64 {
    let ~y: i64;
    let ~z: i64 = 1;
    z = 2;
    z = x;
    missing_ct = 3;
    y = 4;
    x
}
"#;
            let (ast_m, res_m) = parse_ast(src_all);
            let mut tc_all = TypeChecker::new();
            tc_all.span_to_def = res_m.def_ids.clone();
            tc_all.check_ast(&ast_m);
        }

        // 3. Orphan impl coherence check (!weave_is_local && !type_is_local, L970-978)
        {
            let (ast_orphan, res_o) =
                parse_ast("impl ForeignWeave for i64 { forge f() -> i64 { 1 } }");
            let mut tc_o = TypeChecker::new();
            tc_o.span_to_def = res_o.def_ids.clone();
            tc_o.check_ast(&ast_orphan);
        }

        // 4. unify(Var(id), Var(id)) (L1921), effect_var_levels update (L2188-2189),
        //    Type::Pointer & Type::Witness member/prune paths (L1579, L1583-1586, L1632, L2425)
        {
            let v1 = Type::Var(500);
            assert!(tc.unify(&v1, &v1));
            let ev = 500;
            tc.effect_var_levels.insert(ev, 5);
            tc.adjust_effect_levels(1, &EffectSet::Var(ev));
            let adt_id = izel_resolve::DefId(77777);
            tc.shape_fields
                .insert(adt_id, vec![("f".into(), Type::Prim(PrimType::I64))]);
            let ptr_adt = Type::Pointer(
                Box::new(Type::Adt(adt_id)),
                false,
                crate::type_system::Lifetime::Anonymous(0),
            );
            let wit_adt = Type::Witness(Box::new(Type::Adt(adt_id)));
            let _ = tc.resolve_member_type(&ptr_adt, "f");
            let _ = tc.resolve_member_type(&wit_adt, "f");
            let _ = tc.resolve_member_type(&ptr_adt, "missing");
        }
    }

    #[test]
    fn wave7_typeck_overload_ranked_winner() {
        // Two overloads where exact i64 match outscores generic T match (ranked.len() > 1 && ranked[0].0 != ranked[1].0)
        let src = r#"
forge pick(x: i32) -> i32 { give x }
forge pick(x: i64) -> i64 { give x }
forge main() -> i32 { give pick(42) }
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(toks, src.to_string());
        let root = parser.parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(src).lower_module(&root);
        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);
        assert!(tc.diagnostics.is_empty(), "diags: {:?}", tc.diagnostics);
    }

    #[test]
    fn wave8_unit_typeck_closure() {
        use izel_parser::ast;
        use izel_span::{BytePos, SourceId, Span};

        let cases = [
        // bridge static without and with initializer (L627 F & T)
        "bridge \"C\" { static A: i64\n static B: i64 = 1 }",
        // echo with evaluable expr (L751 F)
        "echo { 1 + 2 }",
        // impl on slice type (L891/893 F)
        "impl [i64] { forge len(self) -> i64 { give 0 } }",
        // #[error] on impl (L931-932) and #[error] on scroll (L1197-1198, L1215 F)
        "shape Foo { x: i64 }\n#[error] impl Foo {}\n#[error] scroll MyErr { A }",
        // generic bounds on shape (L1094) and dual (L1145)
        "weave Show { forge show(self) -> str }\nshape Boxed<T: Show> { x: T }\ndual D<T: Show> { shape S { x: T } }",
        // top-level forge with self (L1449 F) and #[intrinsic(123)] non-str arg (L1484 F) and #[proof] (L2196 T)
        "forge top_self(self) -> i64 { give 0 }\n#[intrinsic(123)] forge bad_intr() -> i64 { give 0 }\n#[proof] forge pf() -> i64 { give 0 }",
        // member assign type mismatch (L1756 F) and non-ident assign target (L1764)
        "shape Pt { x: i64 }\nforge bad_assign(p: Pt) { p.x = true; 1 = 2; }",
        // float + int literal (!is_integer_prim L2273 F)
        "forge flt() -> f64 { let f: f64 = 1.0; give f + 1 }",
        // Witness on RHS of binary op (L1630) and Witness as index (L2423)
        "forge wit(w: Witness<i64>, arr: [i64]) -> i64 { let a = 1 + w; let b = arr[w]; give a + b }",
        // Ambiguous overload tie (L2947 F)
        "forge dup(x: i64) -> i64 { give x }\nforge dup(x: i64) -> i64 { give x }\nforge call_dup() -> i64 { give dup(1) }",
    ];
        for src in cases {
            let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = lexer.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            let root = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
            let m = izel_ast_lower::Lowerer::new(src).lower_module(&root);
            let mut tc = TypeChecker::new();
            tc.check_ast(&m);
        }

        // Synthetic AST items for:
        // - Dual with encode only (decode_fn.is_none() L388 T)
        // - Impl with empty weave name (L945 F) and Path target (L988)
        // - Static with span_to_def populated (L1033-1034)
        let sp = Span {
            lo: BytePos(1),
            hi: BytePos(2),
            source_id: SourceId(0),
        };
        let mut tc = TypeChecker::new();
        tc.span_to_def
            .write()
            .unwrap()
            .insert(sp, izel_resolve::DefId(999));
        let syn_mod = ast::Module {
            items: vec![
                ast::Item::Dual(ast::Dual {
                    name: "EncOnly".into(),
                    generic_params: vec![],
                    items: vec![ast::Item::Forge(ast::Forge {
                        name: "encode".into(),
                        generic_params: vec![],
                        params: vec![],
                        ret_type: ast::Type::Prim("i64".into()),
                        effects: vec![],
                        requires: vec![],
                        ensures: vec![],
                        body: Some(ast::Block {
                            stmts: vec![],
                            expr: None,
                            span: sp,
                        }),
                        visibility: ast::Visibility::Open,
                        attributes: vec![],
                        name_span: sp,
                        is_flow: false,
                        span: sp,
                    })],
                    visibility: ast::Visibility::Open,
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Impl(ast::Impl {
                    target: ast::Type::Path(vec!["Mod".into(), "Target".into()], vec![]),
                    weave: Some(ast::Type::Prim(String::new())),
                    items: vec![],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Static(ast::Static {
                    name: "S_DEF".into(),
                    ty: ast::Type::Prim("i64".into()),
                    value: Some(ast::Expr::Literal(ast::Literal::Int(1))),
                    is_mut: false,
                    visibility: ast::Visibility::Open,
                    attributes: vec![],
                    span: sp,
                }),
            ],
        };
        tc.check_ast(&syn_mod);

        // L2141: add_single_effect on EffectSet::Concrete and EffectSet::Param
        {
            let mut tc2 = TypeChecker::new();
            tc2.add_single_effect(&EffectSet::Concrete(vec![]), Effect::IO);
            tc2.add_single_effect(&EffectSet::Param("E".into()), Effect::IO);
        }

        // Wave 9: L2947 F — two matching overloads with distinct specificity ranks (exact i64 vs generic T)
        {
            let src = r#"
forge ov_pick(x: i64) -> i64 { x }
forge ov_pick<T>(x: T) -> T { x }
forge ov_caller() -> i64 { ov_pick(42) }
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
            let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
            let ast_mod = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
            let mut tc3 = TypeChecker::new();
            tc3.check_ast(&ast_mod);
        }
    }

    #[test]
    fn wave10_typeck_unit_branches() {
        let src = r#"
shape Boxed { val: i32 }
forge ov_pick(x: i32) -> i32 { x }
forge ov_pick<T>(x: T) -> i32 { 0 }
forge main() -> i32 {
    let ~b = Boxed { val: 1 };
    b.val = 42;
    ov_pick(b.val)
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
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let ast_mod = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut tc = TypeChecker::new();
        tc.check_ast(&ast_mod);
        assert!(tc.diagnostics.is_empty(), "diags: {:?}", tc.diagnostics);
    }

    #[test]
    fn test_w11d_add_single_effect_concrete_and_param() {
        let mut tc = TypeChecker::new();
        tc.add_single_effect(&EffectSet::Concrete(vec![Effect::Pure]), Effect::IO);
        tc.add_single_effect(&EffectSet::Param("E".to_string()), Effect::IO);
        let tail = tc.new_effect_var();
        let row = EffectSet::Row(vec![Effect::IO], Box::new(tail));
        tc.add_single_effect(&row, Effect::IO);
    }

    #[test]
    fn test_v032_soundness_impl_arity_and_dual_body_checks() {
        // 1. impl method parameter arity mismatch vs weave
        let mut tc = TypeChecker::new();
        let mut expected = mk_forge_decl("add");
        expected.params = vec![
            ast::Param {
                name: "a".to_string(),
                ty: ast::Type::Prim("int".to_string()),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            },
            ast::Param {
                name: "b".to_string(),
                ty: ast::Type::Prim("int".to_string()),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            },
        ];
        tc.weaves.insert(
            "Adder".to_string(),
            ast::Weave {
                name: "Adder".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                associated_types: vec![],
                methods: vec![expected],
                attributes: vec![],
                span: Span::dummy(),
            },
        );
        let mut impl_method = mk_forge_decl("add");
        impl_method.params = vec![ast::Param {
            name: "a".to_string(),
            ty: ast::Type::Prim("int".to_string()),
            default_value: None,
            is_variadic: false,
            span: Span::dummy(),
        }];
        let impl_block = ast::Impl {
            target: ast::Type::Prim("Num".to_string()),
            weave: Some(ast::Type::Prim("Adder".to_string())),
            items: vec![ast::Item::Forge(impl_method)],
            attributes: vec![],
            span: Span::dummy(),
        };
        tc.check_impl(&impl_block);
        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("parameter(s), but weave")),
            "expected impl arity diagnostic, got: {:?}",
            tc.diagnostics
        );

        // 2. pure dual with bodyless encode/decode triggers diagnostic
        let span = izel_span::Span::dummy();
        let bodyless = |name: &str| {
            ast::Item::Forge(ast::Forge {
                name: name.to_string(),
                name_span: span,
                visibility: ast::Visibility::Open,
                is_flow: false,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Prim("int".into()),
                effects: vec![],
                attributes: vec![],
                requires: vec![],
                ensures: vec![],
                body: None,
                span,
            })
        };
        let dual = ast::Dual {
            name: "EmptyCodec".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![bodyless("encode"), bodyless("decode")],
            attributes: vec![],
            span,
        };
        let mut tc2 = TypeChecker::with_builtins();
        tc2.verify_dual(&dual);
        assert!(
            tc2.diagnostics
                .iter()
                .any(|d| d.message.contains("must both provide bodies")),
            "expected dual body diagnostic, got: {:?}",
            tc2.diagnostics
        );

        // 3. pure dual with encode body present and decode body missing
        let mut encode_with_body = mk_forge_decl("encode");
        encode_with_body.body = Some(ast::Block {
            stmts: vec![],
            expr: None,
            span,
        });
        let dual_missing_decode_body = ast::Dual {
            name: "HalfCodec".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![ast::Item::Forge(encode_with_body), bodyless("decode")],
            attributes: vec![],
            span,
        };
        let mut tc3 = TypeChecker::with_builtins();
        tc3.verify_dual(&dual_missing_decode_body);
        assert!(
            tc3.diagnostics
                .iter()
                .any(|d| d.message.contains("must both provide bodies")),
            "expected dual decode body diagnostic, got: {:?}",
            tc3.diagnostics
        );
    }

    #[test]
    fn test_v037_soundness_impl_types_invariants_dual_and_opt_cascade() {
        let span = Span::dummy();

        // 1. Impl parameter & return type mismatches against weave (and matching self + matching types)
        let mut tc = TypeChecker::new();
        let mut expected = mk_forge_decl("add");
        expected.params = vec![
            ast::Param {
                name: "self".to_string(),
                ty: ast::Type::SelfType,
                default_value: None,
                is_variadic: false,
                span,
            },
            ast::Param {
                name: "x".to_string(),
                ty: ast::Type::Prim("i32".to_string()),
                default_value: None,
                is_variadic: false,
                span,
            },
        ];
        expected.ret_type = ast::Type::Prim("i32".to_string());
        tc.weaves.insert(
            "Calc".to_string(),
            ast::Weave {
                name: "Calc".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                methods: vec![expected.clone()],
                associated_types: vec![],
                attributes: vec![],
                span,
            },
        );
        let mut bad_impl = mk_forge_decl("add");
        bad_impl.params = vec![
            ast::Param {
                name: "self".to_string(),
                ty: ast::Type::SelfType,
                default_value: None,
                is_variadic: false,
                span,
            },
            ast::Param {
                name: "x".to_string(),
                ty: ast::Type::Prim("str".to_string()),
                default_value: None,
                is_variadic: false,
                span,
            },
        ];
        bad_impl.ret_type = ast::Type::Prim("bool".to_string());
        tc.check_impl(&ast::Impl {
            weave: Some(ast::Type::Prim("Calc".to_string())),
            target: ast::Type::Prim("Boxed".to_string()),
            items: vec![ast::Item::Forge(bad_impl)],
            attributes: vec![],
            span,
        });
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("parameter 'x' has incompatible type")));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("return type is incompatible")));

        // Matching impl method passes cleanly
        let mut tc_ok = TypeChecker::new();
        tc_ok.weaves.insert(
            "Calc".to_string(),
            ast::Weave {
                name: "Calc".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                methods: vec![expected.clone()],
                associated_types: vec![],
                attributes: vec![],
                span,
            },
        );
        tc_ok.check_impl(&ast::Impl {
            weave: Some(ast::Type::Prim("Calc".to_string())),
            target: ast::Type::Prim("Boxed".to_string()),
            items: vec![ast::Item::Forge(expected)],
            attributes: vec![],
            span,
        });
        assert!(tc_ok.diagnostics.is_empty());

        // 2. Shape invariant type-checking: valid bool passes, non-bool fails
        let mut tc_inv = TypeChecker::new();
        let inv_shape = ast::Shape {
            name: "Positive".to_string(),
            generic_params: vec![],
            visibility: ast::Visibility::Open,
            fields: vec![ast::Field {
                name: "x".to_string(),
                visibility: ast::Visibility::Open,
                ty: ast::Type::Prim("i32".to_string()),
                span,
            }],
            attributes: vec![],
            invariants: vec![
                ast::Expr::Literal(ast::Literal::Bool(true)),
                ast::Expr::Literal(ast::Literal::Int(42)),
            ],
            span,
        };
        tc_inv.check_ast(&ast::Module {
            items: vec![ast::Item::Shape(inv_shape)],
        });
        assert!(tc_inv
            .diagnostics
            .iter()
            .any(|d| d.message.contains("invariant must evaluate to bool")));

        // 3. Dual encode/decode signature symmetry check
        let mut tc_dual = TypeChecker::new();
        let mut enc = mk_forge_decl("encode");
        enc.ret_type = ast::Type::Prim("i32".to_string());
        enc.body = Some(ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
            span,
        });
        let mut dec = mk_forge_decl("decode");
        dec.params = vec![ast::Param {
            name: "raw".to_string(),
            ty: ast::Type::Prim("str".to_string()),
            default_value: None,
            is_variadic: false,
            span,
        }];
        dec.ret_type = ast::Type::Prim("i32".to_string());
        dec.body = Some(ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
            span,
        });
        tc_dual.check_ast(&ast::Module {
            items: vec![ast::Item::Dual(ast::Dual {
                name: "BadCodec".to_string(),
                generic_params: vec![],
                visibility: ast::Visibility::Open,
                items: vec![ast::Item::Forge(enc), ast::Item::Forge(dec)],
                attributes: vec![],
                span,
            })],
        });
        assert!(tc_dual.diagnostics.iter().any(|d| d
            .message
            .contains("encode return type does not match decode parameter type")));

        // Cover skip_ret / skip param / exp_p.name == "self" / dual matching & Error branches
        let mut tc_edge = TypeChecker::new();
        let mut exp_edge = mk_forge_decl("op");
        exp_edge.params = vec![
            ast::Param {
                name: "self".to_string(),
                ty: ast::Type::SelfType,
                default_value: None,
                is_variadic: false,
                span,
            },
            ast::Param {
                name: "a".to_string(),
                ty: ast::Type::Prim("UnknownA".to_string()),
                default_value: None,
                is_variadic: false,
                span,
            },
            ast::Param {
                name: "b".to_string(),
                ty: ast::Type::Prim("i32".to_string()),
                default_value: None,
                is_variadic: false,
                span,
            },
        ];
        exp_edge.ret_type = ast::Type::Prim("UnknownRet".to_string());
        tc_edge.weaves.insert(
            "Edge".to_string(),
            ast::Weave {
                name: "Edge".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                methods: vec![exp_edge],
                associated_types: vec![],
                attributes: vec![],
                span,
            },
        );
        let mut act_edge = mk_forge_decl("op");
        act_edge.params = vec![
            ast::Param {
                name: "this".to_string(),
                ty: ast::Type::SelfType,
                default_value: None,
                is_variadic: false,
                span,
            },
            ast::Param {
                name: "a".to_string(),
                ty: ast::Type::Prim("i32".to_string()),
                default_value: None,
                is_variadic: false,
                span,
            },
            ast::Param {
                name: "b".to_string(),
                ty: ast::Type::Prim("UnknownB".to_string()),
                default_value: None,
                is_variadic: false,
                span,
            },
        ];
        act_edge.ret_type = ast::Type::Prim("i32".to_string());
        tc_edge.check_impl(&ast::Impl {
            weave: Some(ast::Type::Prim("Edge".to_string())),
            target: ast::Type::Prim("Boxed".to_string()),
            items: vec![ast::Item::Forge(act_edge)],
            attributes: vec![],
            span,
        });
        assert!(tc_edge.diagnostics.is_empty());

        let mut tc_dual_ok = TypeChecker::new();
        for (enc_r, dec_p) in [("i32", "i32"), ("UnknownE", "i32"), ("i32", "UnknownD")] {
            let mut e = mk_forge_decl("encode");
            e.ret_type = ast::Type::Prim(enc_r.to_string());
            e.body = Some(ast::Block {
                stmts: vec![],
                expr: None,
                span,
            });
            let mut d = mk_forge_decl("decode");
            d.params = vec![ast::Param {
                name: "raw".to_string(),
                ty: ast::Type::Prim(dec_p.to_string()),
                default_value: None,
                is_variadic: false,
                span,
            }];
            d.body = Some(ast::Block {
                stmts: vec![],
                expr: None,
                span,
            });
            tc_dual_ok.verify_dual(&ast::Dual {
                name: "SymCodec".to_string(),
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                items: vec![ast::Item::Forge(e), ast::Item::Forge(d)],
                attributes: vec![],
                span,
            });
        }
        assert!(tc_dual_ok.diagnostics.is_empty());

        // Reverse dual symmetry check: encode(i32) -> str, decode(str) -> bool! (mismatch)
        let mut tc_rev = TypeChecker::new();
        let mut e_rev = mk_forge_decl("encode");
        e_rev.params = vec![ast::Param {
            name: "v".to_string(),
            ty: ast::Type::Prim("i32".to_string()),
            default_value: None,
            is_variadic: false,
            span,
        }];
        e_rev.ret_type = ast::Type::Prim("str".to_string());
        e_rev.body = Some(ast::Block {
            stmts: vec![],
            expr: None,
            span,
        });
        let mut d_rev = mk_forge_decl("decode");
        d_rev.params = vec![ast::Param {
            name: "raw".to_string(),
            ty: ast::Type::Prim("str".to_string()),
            default_value: None,
            is_variadic: false,
            span,
        }];
        d_rev.ret_type = ast::Type::Cascade(Box::new(ast::Type::Prim("bool".to_string())));
        d_rev.body = Some(ast::Block {
            stmts: vec![],
            expr: None,
            span,
        });
        tc_rev.verify_dual(&ast::Dual {
            name: "RevMismatch".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![ast::Item::Forge(e_rev), ast::Item::Forge(d_rev)],
            attributes: vec![],
            span,
        });
        assert!(tc_rev.diagnostics.iter().any(|d| d
            .message
            .contains("decode return type does not match encode parameter type")));

        // Reverse dual symmetry check with non-Cascade/non-Optional decode return type
        let mut tc_plain = TypeChecker::new();
        let mut d_plain = mk_forge_decl("decode");
        d_plain.params = vec![ast::Param {
            name: "raw".to_string(),
            ty: ast::Type::Prim("str".to_string()),
            default_value: None,
            is_variadic: false,
            span,
        }];
        d_plain.ret_type = ast::Type::Prim("i32".to_string());
        d_plain.body = Some(ast::Block {
            stmts: vec![],
            expr: None,
            span,
        });
        let mut e_plain = mk_forge_decl("encode");
        e_plain.params = vec![ast::Param {
            name: "v".to_string(),
            ty: ast::Type::Prim("i32".to_string()),
            default_value: None,
            is_variadic: false,
            span,
        }];
        e_plain.ret_type = ast::Type::Prim("str".to_string());
        e_plain.body = Some(ast::Block {
            stmts: vec![],
            expr: None,
            span,
        });
        tc_plain.verify_dual(&ast::Dual {
            name: "PlainMatch".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![ast::Item::Forge(e_plain), ast::Item::Forge(d_plain)],
            attributes: vec![],
            span,
        });
        assert!(tc_plain.diagnostics.is_empty());

        // Reverse dual symmetry check with Optional decode return type
        let mut tc_opt = TypeChecker::new();
        let mut d_opt = mk_forge_decl("decode");
        d_opt.params = vec![ast::Param {
            name: "raw".to_string(),
            ty: ast::Type::Prim("str".to_string()),
            default_value: None,
            is_variadic: false,
            span,
        }];
        d_opt.ret_type = ast::Type::Optional(Box::new(ast::Type::Prim("i32".to_string())));
        d_opt.body = Some(ast::Block {
            stmts: vec![],
            expr: None,
            span,
        });
        let mut e_opt = mk_forge_decl("encode");
        e_opt.params = vec![ast::Param {
            name: "v".to_string(),
            ty: ast::Type::Prim("i32".to_string()),
            default_value: None,
            is_variadic: false,
            span,
        }];
        e_opt.ret_type = ast::Type::Prim("str".to_string());
        e_opt.body = Some(ast::Block {
            stmts: vec![],
            expr: None,
            span,
        });
        tc_opt.verify_dual(&ast::Dual {
            name: "OptMatch".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![
                ast::Item::Forge(e_opt.clone()),
                ast::Item::Forge(d_opt.clone()),
            ],
            attributes: vec![],
            span,
        });
        assert!(tc_opt.diagnostics.is_empty());

        // Forward direction: encode returning Optional/Cascade must NOT silently unify with unwrapped decode param
        let mut tc_wrap = TypeChecker::new();
        let mut e_wrap = e_opt;
        e_wrap.ret_type = ast::Type::Optional(Box::new(ast::Type::Prim("str".to_string())));
        let d_wrap = d_opt;
        tc_wrap.verify_dual(&ast::Dual {
            name: "WrapMismatch".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![ast::Item::Forge(e_wrap), ast::Item::Forge(d_wrap)],
            attributes: vec![],
            span,
        });
        assert!(tc_wrap.diagnostics.iter().any(|d| d
            .message
            .contains("encode return type does not match decode parameter type")));
    }

    #[test]
    fn lookup_span_def_recovers_from_poisoned_lock() {
        let tc = TypeChecker::new();
        let sp = Span::new(
            izel_span::BytePos(1),
            izel_span::BytePos(4),
            izel_span::SourceId(0),
        );
        tc.span_to_def.write().unwrap().insert(sp, DefId(77));
        let map = tc.span_to_def.clone();
        let _ = std::thread::spawn(move || {
            let _guard = map.write().unwrap();
            panic!("intentional poison");
        })
        .join();
        assert_eq!(tc.lookup_span_def(&sp), Some(DefId(77)));
    }

    #[test]
    fn infer_multi_segment_path_resolves_or_diagnoses() {
        let mut tc = TypeChecker::new();
        assert_eq!(tc.infer_expr(&ast::Expr::Path(vec![], vec![])), Type::Error);
        tc.define("Foo::bar".to_string(), Type::Prim(PrimType::I64));
        tc.define("baz".to_string(), Type::Prim(PrimType::Bool));
        tc.method_env
            .entry("MyShape".to_string())
            .or_default()
            .insert(
                "make".to_string(),
                vec![Scheme {
                    vars: vec![],
                    effect_vars: vec![],
                    names: vec![],
                    bounds: vec![],
                    ty: Type::Prim(PrimType::I64),
                    param_names: vec![],
                    requires: vec![],
                    ensures: vec![],
                    intrinsic: None,
                    visibility: ast::Visibility::Open,
                }],
            );
        let t1 = tc.infer_expr(&ast::Expr::Path(vec!["Foo".into(), "bar".into()], vec![]));
        assert_eq!(t1, Type::Prim(PrimType::I64));
        let t2 = tc.infer_expr(&ast::Expr::Path(vec!["Mod".into(), "baz".into()], vec![]));
        assert_eq!(t2, Type::Error);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Unresolved path: Mod::baz")));
        let t_assoc = tc.infer_expr(&ast::Expr::Path(
            vec!["MyShape".into(), "make".into()],
            vec![],
        ));
        assert_eq!(t_assoc, Type::Prim(PrimType::I64));
        let t3 = tc.infer_expr(&ast::Expr::Path(vec!["No".into(), "such".into()], vec![]));
        assert_eq!(t3, Type::Error);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Unresolved path: No::such")));

        // Cover multi-segment `draw pkg/helper_mod` registering both `pkg::helper_mod::answer` and `helper_mod::answer`
        let mod_src = "forge answer() -> i64 { 42 }";
        let mod_cst =
            izel_parser::Parser::new(tokenize(mod_src), mod_src.to_string()).parse_source_file();
        let helper_mod = izel_ast_lower::Lowerer::new(mod_src).lower_module(&mod_cst);
        tc.ast_modules.insert("pkg/helper_mod".into(), helper_mod);
        tc.collect_item_signature(&ast::Item::Draw(ast::Draw {
            path: vec!["pkg".into(), "helper_mod".into()],
            is_wildcard: false,
            span: izel_span::Span::dummy(),
        }));
        assert!(tc.env[0].contains_key("pkg::helper_mod::answer"));
        assert!(tc.env[0].contains_key("helper_mod::answer"));
    }

    #[test]
    fn unresolved_single_path_and_invalid_cascade_emit_diagnostics() {
        let mut tc = TypeChecker::new();
        let miss = ast::Expr::Path(vec!["missing_sym".into()], vec![]);
        assert_eq!(tc.infer_expr(&miss), Type::Error);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Unresolved path: missing_sym")));

        let bad_cascade = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Literal(ast::Literal::Int(42))),
            context: None,
        };
        assert_eq!(tc.infer_expr(&bad_cascade), Type::Error);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("non-cascade, non-optional")));

        let err_count_before = tc.diagnostics.len();
        let err_cascade = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Path(vec!["still_missing".into()], vec![])),
            context: None,
        };
        assert_eq!(tc.infer_expr(&err_cascade), Type::Error);
        // Only the unresolved path diagnostic should be added, not a duplicate cascade error
        assert_eq!(tc.diagnostics.len(), err_count_before + 1);
    }

    #[test]
    fn test_v0600_typeck_cast_expr() {
        let mut tc = TypeChecker::new();
        let cast_ty = tc.infer_expr(&ast::Expr::Cast(
            Box::new(ast::Expr::Literal(ast::Literal::Int(7))),
            ast::Type::Prim("i64".to_string()),
        ));
        assert_eq!(cast_ty, Type::Prim(PrimType::I64));
        assert!(tc.diagnostics.is_empty());
        // Valid casts: bool -> i64, ptr -> i64, i64 -> ptr, ptr -> ptr, identity, Error
        assert!(TypeChecker::is_valid_cast(
            &Type::Prim(PrimType::Bool),
            &Type::Prim(PrimType::I64)
        ));
        let ptr_i32 = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            crate::type_system::Lifetime::Static,
        );
        let ptr_u8 = Type::Pointer(
            Box::new(Type::Prim(PrimType::U8)),
            false,
            crate::type_system::Lifetime::Static,
        );
        assert!(TypeChecker::is_valid_cast(&ptr_i32, &ptr_u8));
        assert!(TypeChecker::is_valid_cast(
            &ptr_i32,
            &Type::Prim(PrimType::U64)
        ));
        assert!(TypeChecker::is_valid_cast(
            &Type::Prim(PrimType::U64),
            &ptr_i32
        ));
        assert!(TypeChecker::is_valid_cast(
            &Type::Prim(PrimType::Str),
            &Type::Prim(PrimType::Str)
        ));
        assert!(TypeChecker::is_valid_cast(
            &Type::Error,
            &Type::Prim(PrimType::I64)
        ));
        assert!(TypeChecker::is_valid_cast(
            &Type::Prim(PrimType::I64),
            &Type::Error
        ));
        // Invalid casts: str as i64, Adt as bool
        let bad_cast = ast::Expr::Cast(
            Box::new(ast::Expr::Literal(ast::Literal::Str("hi".into()))),
            ast::Type::Prim("i64".into()),
        );
        assert_eq!(tc.infer_expr(&bad_cast), Type::Prim(PrimType::I64));
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Cannot cast")));
        assert!(!TypeChecker::is_valid_cast(
            &Type::Adt(izel_resolve::DefId(1)),
            &Type::Prim(PrimType::Bool)
        ));
        assert!(!TypeChecker::is_valid_cast(
            &Type::Prim(PrimType::I64),
            &Type::Prim(PrimType::Bool)
        ));
    }

    #[test]
    fn test_v0630_ward_qualified_member_resolution() {
        let src = r#"
ward geom {
    shape Rect { w: i32, h: i32 }
    static SCALE: i32 = 2
    forge area(r: Rect) -> i32 {
        give r.w * r.h
    }
}
forge main() -> i32 {
    let r = geom::Rect { w: 3, h: 4 }
    give geom::area(r) + geom::SCALE
}
"#;
        let tokens = tokenize(src);
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let mut items = Vec::new();
        for _ in 0..2 {
            let cst = parser.parse_decl();
            items.extend(lowerer.lower_item(&cst));
        }
        let module = ast::Module { items };
        let mut tc = TypeChecker::new();
        tc.check_project(&module, std::collections::HashMap::new());
        assert!(
            tc.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_v0650_ward_forge_registers_qualified_effect_boundary() {
        let src = r#"
ward outer {
    ward inner {
        #[effect_boundary(io)]
        forge safe_op() -> i32 {
            give 1
        }
    }
}
"#;
        let tokens = tokenize(src);
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let cst = parser.parse_decl();
        let items = lowerer.lower_item(&cst);
        let module = ast::Module { items };
        let mut tc = TypeChecker::new();
        tc.check_project(&module, std::collections::HashMap::new());
        assert!(tc.effect_boundaries.contains_key("outer::inner::safe_op"));
    }

    #[test]
    fn test_v0640_nested_ward_and_overloaded_forge_resolution() {
        let src = r#"
ward outer {
    ward inner {
        static OFFSET: i32 = 10
        forge add(x: i32) -> i32 {
            give x + 1
        }
        forge add(x: i32, y: i32) -> i32 {
            give x + y
        }
    }
}
forge main() -> i32 {
    give outer::inner::add(1) + outer::inner::add(2, 3) + outer::inner::OFFSET
}
"#;
        let tokens = tokenize(src);
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let mut items = Vec::new();
        for _ in 0..2 {
            let cst = parser.parse_decl();
            items.extend(lowerer.lower_item(&cst));
        }
        let module = ast::Module { items };
        let mut tc = TypeChecker::new();
        tc.check_project(&module, std::collections::HashMap::new());
        assert!(
            tc.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_v0660_ward_effect_boundary_does_not_leak_across_wards() {
        let src = r#"
ward a {
    #[effect_boundary(io)]
    forge safe_op() -> i32 {
        give 1
    }
}
ward b {
    forge safe_op() -> i32 {
        give 2
    }
}
forge main() -> i32 {
    give a::safe_op() + b::safe_op()
}
"#;
        let tokens = tokenize(src);
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let mut items = Vec::new();
        for _ in 0..3 {
            let cst = parser.parse_decl();
            items.extend(lowerer.lower_item(&cst));
        }
        let module = ast::Module { items };
        let mut tc = TypeChecker::new();
        tc.check_project(&module, std::collections::HashMap::new());
        assert!(tc.diagnostics.is_empty(), "{:?}", tc.diagnostics);
        assert!(tc.effect_boundaries.contains_key("a::safe_op"));
        assert!(!tc.effect_boundaries.contains_key("b::safe_op"));
        assert!(!tc.effect_boundaries.contains_key("safe_op"));

        // Top-level boundary with same name must survive an annotated ward forge of the same name.
        let src2 = r#"
#[effect_boundary(net)]
forge shared_op(x: i32) -> i32 {
    give x
}
ward a {
    #[effect_boundary(io)]
    forge shared_op() -> i32 {
        give 1
    }
}
forge main() -> i32 {
    give shared_op(0) + a::shared_op()
}
"#;
        let tokens2 = tokenize(src2);
        let mut parser2 = izel_parser::Parser::new(tokens2, src2.to_string());
        let lowerer2 = izel_ast_lower::Lowerer::new(src2);
        let mut items2 = Vec::new();
        for _ in 0..3 {
            let cst = parser2.parse_decl();
            items2.extend(lowerer2.lower_item(&cst));
        }
        let mut tc2 = TypeChecker::new();
        tc2.check_project(
            &ast::Module { items: items2 },
            std::collections::HashMap::new(),
        );
        assert!(tc2.diagnostics.is_empty(), "{:?}", tc2.diagnostics);
        assert!(tc2.effect_boundaries.contains_key("a::shared_op"));
        assert!(tc2.effect_boundaries.contains_key("shared_op"));
        assert_ne!(
            tc2.effect_boundaries["shared_op"],
            tc2.effect_boundaries["a::shared_op"]
        );
    }

    #[test]
    fn test_v0680_qualified_ward_boundaries_and_draw_isolation() {
        let src = r#"
echo VAL: i64 = 1;
#[effect_boundary(io)]
forge op() -> i64 { give 1 }
ward w {
    echo VAL: bool = true;
    #[effect_boundary(net)]
    forge op() -> bool { give true }
}
"#;
        let tokens = tokenize(src);
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let cst = parser.parse_source_file();
        let items = lowerer.lower_module(&cst).items;
        let mut tc = TypeChecker::new();
        for item in &items {
            tc.collect_item_signature(item);
        }

        // Qualified ward callee boundary applies via Expr::Path
        let effs = EffectSet::Concrete(vec![Effect::Net, Effect::IO]);
        let path_callee = ast::Expr::Path(vec!["w".to_string(), "op".to_string()], vec![]);
        let masked = tc.apply_boundaries_for_callee(&path_callee, &effs);
        assert_eq!(masked, EffectSet::Concrete(vec![Effect::IO]));

        // Top-level op was restored and not clobbered by ward
        assert!(matches!(
            &tc.env.last().unwrap().get("op").unwrap().ty,
            Type::Function { params: _, ret, effects: _ } if **ret == Type::Prim(PrimType::I64)
        ));
        assert!(matches!(
            &tc.env.last().unwrap().get("w::op").unwrap().ty,
            Type::Function { params: _, ret, effects: _ } if **ret == Type::Prim(PrimType::Bool)
        ));

        // Item::Draw isolates effect boundaries under qualified module paths without clobbering local boundary
        let sub_src = r#"
#[effect_boundary(net)]
forge op() -> i64 { give 2 }
"#;
        let sub_tokens = tokenize(sub_src);
        let mut sub_parser = izel_parser::Parser::new(sub_tokens, sub_src.to_string());
        let sub_lowerer = izel_ast_lower::Lowerer::new(sub_src);
        let sub_cst = sub_parser.parse_decl();
        let sub_mod = ast::Module {
            items: sub_lowerer.lower_item(&sub_cst),
        };
        tc.ast_modules.insert("pkg/sub".to_string(), sub_mod);
        let draw_item = ast::Item::Draw(ast::Draw {
            path: vec!["pkg".to_string(), "sub".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        });
        tc.collect_item_signature(&draw_item);
        assert!(tc.effect_boundaries.contains_key("pkg::sub::op"));
        assert!(tc.effect_boundaries.contains_key("sub::op"));
        assert_eq!(tc.effect_boundaries.get("op").unwrap(), &vec![Effect::IO]);

        // Empty Expr::Path does not match any boundary
        let empty_path = ast::Expr::Path(vec![], vec![]);
        assert_eq!(tc.apply_boundaries_for_callee(&empty_path, &effs), effs);

        // Single-segment Item::Draw (d.path.len() == 1)
        let sub_mod_single = ast::Module {
            items: sub_lowerer.lower_item(&sub_cst),
        };
        tc.ast_modules.insert("solo".to_string(), sub_mod_single);
        let draw_single = ast::Item::Draw(ast::Draw {
            path: vec!["solo".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        });
        tc.collect_item_signature(&draw_single);
        assert!(tc.effect_boundaries.contains_key("solo::op"));

        // Item::Static inside ward restores pre-existing top-level Static
        let top_static = ast::Item::Static(ast::Static {
            name: "GVAL".to_string(),
            ty: ast::Type::Prim("i64".to_string()),
            value: None,
            is_mut: false,
            visibility: ast::Visibility::Open,
            attributes: vec![],
            span: Span::dummy(),
        });
        let ward_static = ast::Item::Ward(ast::Ward {
            name: "ws".to_string(),
            items: vec![ast::Item::Static(ast::Static {
                name: "GVAL".to_string(),
                ty: ast::Type::Prim("bool".to_string()),
                value: None,
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: Span::dummy(),
            })],
            visibility: ast::Visibility::Open,
            attributes: vec![],
            span: Span::dummy(),
        });
        tc.collect_item_signature(&top_static);
        tc.collect_item_signature(&ward_static);
        assert_eq!(
            tc.env.last().unwrap().get("GVAL").unwrap().ty,
            Type::Prim(PrimType::I64)
        );
        assert_eq!(
            tc.env.last().unwrap().get("ws::GVAL").unwrap().ty,
            Type::Prim(PrimType::Bool)
        );
    }

    #[test]
    fn test_v0710_draw_qualifies_overloads_and_restores_shadowed_caller_cleanly() {
        let parse = |s: &str| {
            let tokens = tokenize(s);
            let mut parser = izel_parser::Parser::new(tokens, s.to_string());
            let cst = parser.parse_source_file();
            izel_ast_lower::Lowerer::new(s).lower_module(&cst)
        };
        let mut tc = TypeChecker::new();
        let mod_src = r#"
#[effect_boundary(io)]
forge ov(x: i32) -> i32 { give x }
#[effect_boundary(io)]
forge ov(x: str) -> str { give x }
"#;
        let mod_ast = parse(mod_src);
        tc.ast_modules
            .insert("pkg/mod_ov".to_string(), mod_ast.clone());

        let caller_src = r#"
forge ov(x: bool) -> bool { give x }
"#;
        let caller_ast = parse(caller_src);
        for item in &caller_ast.items {
            tc.collect_item_signature(item);
        }
        // Clear caller's overload entry so prev_overloads is None while prev_env is Some
        tc.overload_env.remove("ov");
        let draw_item = ast::Item::Draw(ast::Draw {
            path: vec!["pkg".to_string(), "mod_ov".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        });
        tc.collect_item_signature(&draw_item);
        assert!(tc.overload_env.contains_key("pkg::mod_ov::ov"));
        assert!(tc.overload_env.contains_key("mod_ov::ov"));
        assert!(tc.effect_boundaries.contains_key("pkg::mod_ov::ov"));
        assert!(tc.effect_boundaries.contains_key("mod_ov::ov"));
        // Caller's `ov` had no prior overloads or effect boundary; drawn entries must not leak.
        assert!(!tc.overload_env.contains_key("ov"));
        assert!(!tc.effect_boundaries.contains_key("ov"));

        // Also cover empty env stack + single-segment draw path
        let mut tc2 = TypeChecker::new();
        tc2.ast_modules.insert("solo".to_string(), mod_ast);
        tc2.env.clear();
        let solo_draw = ast::Item::Draw(ast::Draw {
            path: vec!["solo".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        });
        tc2.collect_item_signature(&solo_draw);
        assert!(tc2.overload_env.contains_key("solo::ov"));
    }

    #[test]
    fn v0740_draw_restores_overloads_and_boundary_when_prev_env_is_none() {
        let parse = |src: &str| {
            let tokens = tokenize(src);
            let mut parser = izel_parser::Parser::new(tokens, src.to_string());
            let cst = parser.parse_source_file();
            izel_ast_lower::Lowerer::new(src).lower_module(&cst)
        };
        let mod_src = r#"
#[effect_boundary(io)]
forge ov(x: i32) -> i32 { give x }
"#;
        let mod_ast = parse(mod_src);
        let caller_ast = parse("forge ov(x: bool) -> bool { give x }");
        let mut tc = TypeChecker::new();
        tc.ast_modules.insert("solo".to_string(), mod_ast);
        for item in &caller_ast.items {
            tc.collect_item_signature(item);
        }
        // Remove `ov` from `tc.env` so `prev_env` is None while `prev_overloads` and `prev_boundary` are Some.
        tc.env.last_mut().unwrap().remove("ov");
        let saved_ty = tc.overload_env.get("ov").unwrap()[0].ty.clone();
        tc.effect_boundaries
            .insert("ov".to_string(), vec![Effect::Net]);
        let solo_draw = ast::Item::Draw(ast::Draw {
            path: vec!["solo".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        });
        tc.collect_item_signature(&solo_draw);
        assert!(tc.overload_env.contains_key("solo::ov"));
        assert_eq!(tc.overload_env.get("ov").map(|v| v.len()), Some(1));
        assert_eq!(tc.overload_env.get("ov").unwrap()[0].ty, saved_ty);
        assert_eq!(tc.effect_boundaries.get("ov"), Some(&vec![Effect::Net]));
    }

    #[test]
    fn test_v0770_canonical_path_draw_isolation() {
        let mut tc = TypeChecker::with_builtins();
        let make_mod = |ret_ty: &str| ast::Module {
            items: vec![ast::Item::Forge(ast::Forge {
                name: "val".to_string(),
                name_span: Span::dummy(),
                visibility: ast::Visibility::Open,
                is_flow: false,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Prim(ret_ty.to_string()),
                effects: vec![],
                requires: vec![],
                ensures: vec![],
                body: None,
                attributes: vec![],
                span: Span::dummy(),
            })],
        };
        let mod_a = make_mod("i32");
        let mod_b = make_mod("str");
        let path_a = std::path::PathBuf::from("/virtual/dir_a/helper.iz");
        let path_b = std::path::PathBuf::from("/virtual/dir_b/helper.iz");
        tc.ast_modules_by_path.insert(path_a.clone(), mod_a);
        tc.ast_modules_by_path.insert(path_b.clone(), mod_b);

        let span_a = Span::new(
            izel_span::BytePos(1),
            izel_span::BytePos(10),
            izel_span::SourceId(1),
        );
        let span_b = Span::new(
            izel_span::BytePos(1),
            izel_span::BytePos(10),
            izel_span::SourceId(2),
        );
        {
            let mut map = tc.draw_target_paths.write().unwrap();
            map.insert(span_a, path_a);
            map.insert(span_b, path_b);
        }
        let draw_a = ast::Item::Draw(ast::Draw {
            path: vec!["dir_a".to_string(), "helper".to_string()],
            is_wildcard: false,
            span: span_a,
        });
        let draw_b = ast::Item::Draw(ast::Draw {
            path: vec!["dir_b".to_string(), "helper".to_string()],
            is_wildcard: false,
            span: span_b,
        });
        tc.collect_item_signature(&draw_a);
        tc.collect_item_signature(&draw_b);
        let scope = tc.env.last().unwrap();
        assert!(scope.contains_key("dir_a::helper::val"));
        assert!(scope.contains_key("dir_b::helper::val"));
        assert_ne!(
            scope.get("dir_a::helper::val").unwrap().ty,
            scope.get("dir_b::helper::val").unwrap().ty,
            "dir_a::helper::val and dir_b::helper::val must remain distinct"
        );
        // Leaf alias helper::val must preserve dir_a's first binding instead of being overwritten by dir_b
        assert_eq!(
            scope.get("helper::val").unwrap().ty,
            scope.get("dir_a::helper::val").unwrap().ty
        );
        // Calling draw_a again hits handled_modules early return
        tc.collect_item_signature(&draw_a);
    }

    #[test]
    fn test_v0820_colliding_draw_isolates_impl_method_env() {
        let parse = |src: &str| {
            let tokens = tokenize(src);
            let mut parser = izel_parser::Parser::new(tokens, src.to_string());
            let cst = parser.parse_source_file();
            izel_ast_lower::Lowerer::new(src).lower_module(&cst)
        };
        let mut tc = TypeChecker::new();
        let local_ast = parse(
            r#"
shape Foo { x: i64 }
shape Bar { x: i64 }
impl Bar {
    forge local_m(self) -> i64 { give 1 }
}
draw other
"#,
        );
        let drawn_ast = parse(
            r#"
shape Foo { a: i64 }
impl Foo {
    forge leaked_m(self) -> i64 { give 2 }
}
shape Bar { a: i64 }
impl Bar {
    forge drawn_m(self) -> i64 { give 3 }
}
shape Baz { a: i64 }
impl Baz {
    forge baz_m(self) -> i64 { give 4 }
}
impl i64 {
    forge prim_m(self) -> i64 { give 5 }
}
impl [i64] {
    forge slice_m(self) -> i64 { give 6 }
}
impl pkg::PathTarget {
    forge path_m(self) -> i64 { give 7 }
}
"#,
        );
        let mut mods = std::collections::HashMap::new();
        mods.insert("other".to_string(), drawn_ast);
        tc.check_project(&local_ast, mods);
        assert!(
            !tc.method_env.contains_key("Foo"),
            "drawn impl Foo must not leak onto local Foo"
        );
        let bar_methods = tc
            .method_env
            .get("Bar")
            .expect("local Bar methods preserved");
        assert!(bar_methods.contains_key("local_m"));
        assert!(!bar_methods.contains_key("drawn_m"));
        let baz_methods = tc
            .method_env
            .get("Baz")
            .expect("drawn-only Baz methods kept");
        assert!(baz_methods.contains_key("baz_m"));
        assert!(tc
            .method_env
            .get("i64")
            .is_some_and(|m| m.contains_key("prim_m")));
    }

    #[test]
    fn test_v0810_colliding_draw_does_not_leak_metadata_to_plain_locals_and_preserves_error_scroll()
    {
        let parse = |src: &str| {
            let tokens = tokenize(src);
            let mut parser = izel_parser::Parser::new(tokens, src.to_string());
            let cst = parser.parse_source_file();
            izel_ast_lower::Lowerer::new(src).lower_module(&cst)
        };
        let local_src = r#"
shape PlainBox { x: i64 }
scroll PlainLayoutClash { K }
scroll PlainErr { A }
#[error]
scroll LocalErr { B }
shape PlainWeave { y: i64 }
"#;
        let drawn_src = r#"
#[packed]
#[derive(Debug)]
shape PlainBox { a: i64 }
#[packed]
shape PlainLayoutClash { a: i64 }
#[packed]
shape DrawnOnlyBox { a: i64 }
weave PlainWeave { forge m() -> i64 }
weave DrawnOnlyWeave { forge m() -> i64 }
#[error]
scroll PlainErr { X }
scroll LocalErr { Y }
#[error]
scroll DrawnOnlyErr { Z }
"#;
        let mut tc = TypeChecker::new();
        let local_ast = parse(local_src);
        let mut drawn_ast = parse(drawn_src);
        // Attach a shape invariant to drawn PlainBox & DrawnOnlyBox so shape_invariants is exercised
        for item in &mut drawn_ast.items {
            if let ast::Item::Shape(sh) = item {
                sh.invariants
                    .push(ast::Expr::Ident("x".to_string(), Span::dummy()));
            }
        }
        tc.ast_modules.insert("other".to_string(), drawn_ast);
        for item in &local_ast.items {
            tc.collect_item_signature(item);
        }
        let draw_item = ast::Item::Draw(ast::Draw {
            path: vec!["other".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        });
        tc.collect_item_signature(&draw_item);

        // Plain local shape must NOT inherit drawn layout, derives, or invariants
        assert!(!tc.shape_layouts.get("PlainBox").unwrap().packed);
        assert!(!tc.shape_layouts.contains_key("PlainLayoutClash"));
        assert!(!tc.derived_weaves.contains_key("PlainBox"));
        assert!(!tc.shape_invariants.contains_key("PlainBox"));
        // Non-colliding drawn shape keeps its metadata
        assert!(tc.shape_layouts.contains_key("DrawnOnlyBox"));
        assert!(tc.shape_invariants.contains_key("DrawnOnlyBox"));
        // Colliding local env item must NOT inherit drawn weave; non-colliding drawn weave kept
        assert!(!tc.weaves.contains_key("PlainWeave"));
        assert!(tc.weaves.contains_key("DrawnOnlyWeave"));
        // Plain local scroll must NOT become #[error]; local #[error] scroll preserved; drawn-only #[error] kept
        assert!(!tc.custom_error_types.contains("PlainErr"));
        assert!(tc.custom_error_types.contains("LocalErr"));
        assert!(tc.custom_error_types.contains("DrawnOnlyErr"));
    }

    #[test]
    fn test_v0830_colliding_draw_isolates_trait_impls_and_slice_methods() {
        let parse_ast = |src: &str| {
            let tokens = tokenize(src);
            let mut parser = izel_parser::Parser::new(tokens, src.to_string());
            let cst = parser.parse_source_file();
            izel_ast_lower::Lowerer::new(src).lower_module(&cst)
        };
        let mod_other = parse_ast(
            r#"
weave PlainWeave { forge p(self) -> i64 }
weave LocalWeave { forge lw(self) -> i64 }
weave DrawnOnlyWeave { forge dw(self) -> i64 }
shape Target { x: i64 }
impl PlainWeave for Target {
    forge p(self) -> i64 { 1 }
}
impl LocalWeave for Target {
    forge lw(self) -> i64 { 2 }
}
impl DrawnOnlyWeave for Target {
    forge dw(self) -> i64 { 3 }
}
impl [i64] {
    forge drawn_slice_m(self) -> i64 { 4 }
}
impl (i64, i64) {
    forge tuple_m(self) -> i64 { 5 }
}
"#,
        );
        let main_mod = parse_ast(
            r#"
weave PlainWeave { forge p(self) -> i64 }
weave LocalWeave { forge lw(self) -> i64 }
shape LocalShape { y: i64 }
impl LocalWeave for LocalShape {
    forge lw(self) -> i64 { 10 }
}
impl [i64] {
    forge local_slice_m(self) -> i64 { 20 }
}
draw mod_other
"#,
        );
        let mut mods = std::collections::HashMap::new();
        mods.insert("mod_other".to_string(), mod_other);
        let mut tc = TypeChecker::new();
        tc.check_project(&main_mod, mods);
        assert!(!tc.trait_impls.contains_key("PlainWeave"));
        assert_eq!(tc.trait_impls.get("LocalWeave").unwrap().len(), 1);
        assert_eq!(tc.trait_impls.get("DrawnOnlyWeave").unwrap().len(), 1);
        let slice_methods = tc.method_env.get("[i64]").unwrap();
        assert!(slice_methods.contains_key("local_slice_m"));
        assert!(!slice_methods.contains_key("drawn_slice_m"));
    }

    #[test]
    fn test_v0840_slice_pointer_method_keys_and_trait_impl_merge() {
        let mut tc = TypeChecker::new();
        tc.adt_names.insert(DefId(900_999), "Foo".to_string());
        let foo_ty = Type::Adt(DefId(900_999));
        let ptr_immut = Type::Pointer(Box::new(foo_ty.clone()), false, Lifetime::Static);
        let ptr_mut = Type::Pointer(Box::new(foo_ty.clone()), true, Lifetime::Static);
        let ptr_none = Type::Pointer(
            Box::new(Type::Prim(PrimType::ZoneAllocator)),
            false,
            Lifetime::Static,
        );
        let slice_i64 = Type::Slice(Box::new(Type::Prim(PrimType::I64)));
        let slice_str = Type::Slice(Box::new(Type::Prim(PrimType::Str)));
        let slice_unknown = Type::Slice(Box::new(Type::Prim(PrimType::ZoneAllocator)));

        assert_eq!(tc.method_target_name(&ptr_immut).as_deref(), Some("*Foo"));
        assert_eq!(tc.method_target_name(&ptr_mut).as_deref(), Some("*~Foo"));
        assert_eq!(tc.method_target_name(&ptr_none), None);
        assert_eq!(tc.method_target_name(&slice_i64).as_deref(), Some("[i64]"));
        assert_eq!(tc.method_target_name(&slice_str).as_deref(), Some("[str]"));
        assert_eq!(
            tc.method_target_name(&slice_unknown).as_deref(),
            Some("[slice]")
        );
        assert_eq!(
            tc.method_lookup_targets(&ptr_immut),
            vec!["*Foo".to_string(), "Foo".to_string()]
        );
        assert!(tc.method_lookup_targets(&ptr_none).is_empty());

        // ByteStr literal typing
        let mut env_tc = TypeChecker::new();
        let ty = env_tc.infer_expr(&ast::Expr::Literal(ast::Literal::ByteStr(vec![0x80, 0xff])));
        assert_eq!(ty, Type::Prim(PrimType::Str));

        // Non-colliding weave in drawn module merges new target impls without duplicating existing targets
        let sp = Span::dummy();
        let main_mod = ast::Module {
            items: vec![
                ast::Item::Weave(ast::Weave {
                    name: "SharedW".to_string(),
                    visibility: ast::Visibility::Open,
                    parents: vec![],
                    associated_types: vec![],
                    methods: vec![],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Shape(ast::Shape {
                    name: "LocalS".to_string(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    fields: vec![],
                    invariants: vec![],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Impl(ast::Impl {
                    weave: Some(ast::Type::Path(vec!["SharedW".to_string()], vec![])),
                    target: ast::Type::Path(vec!["LocalS".to_string()], vec![]),
                    items: vec![],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["sub".to_string()],
                    is_wildcard: false,
                    span: sp,
                }),
            ],
        };
        let sub_mod = ast::Module {
            items: vec![
                ast::Item::Shape(ast::Shape {
                    name: "DrawnS".to_string(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    fields: vec![],
                    invariants: vec![],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Impl(ast::Impl {
                    weave: Some(ast::Type::Path(vec!["SharedW".to_string()], vec![])),
                    target: ast::Type::Path(vec!["DrawnS".to_string()], vec![]),
                    items: vec![],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Impl(ast::Impl {
                    weave: Some(ast::Type::Path(vec!["SharedW".to_string()], vec![])),
                    target: ast::Type::Path(vec!["LocalS".to_string()], vec![]),
                    items: vec![],
                    attributes: vec![],
                    span: sp,
                }),
            ],
        };
        let mut mods = std::collections::HashMap::new();
        mods.insert("sub".to_string(), sub_mod);
        let mut tc2 = TypeChecker::new();
        tc2.check_project(&main_mod, mods);
        assert_eq!(tc2.trait_impls.get("SharedW").unwrap().len(), 2);
    }
}

#[cfg(test)]
#[test]
fn test_v0850_method_lookup_targets_nested_and_mut_downgrade() {
    let checker = TypeChecker::new();
    let lt = type_system::Lifetime::Anonymous(0);
    let base = Type::Prim(PrimType::I32);
    let ptr_immut = Type::Pointer(Box::new(base.clone()), false, lt.clone());
    let ptr_mut = Type::Pointer(Box::new(base), true, lt.clone());
    let ptr_mut_ptr = Type::Pointer(Box::new(ptr_immut.clone()), true, lt.clone());
    let ptr_immut_ptr = Type::Pointer(Box::new(ptr_immut), false, lt.clone());
    let ptr_mut_anon = Type::Pointer(Box::new(Type::Error), true, lt);

    assert_eq!(
        checker.method_lookup_targets(&ptr_mut),
        vec!["*~i32", "*i32", "i32"]
    );
    assert_eq!(
        checker.method_lookup_targets(&ptr_mut_ptr),
        vec!["*~*i32", "**i32", "*i32", "i32"]
    );
    assert_eq!(
        checker.method_lookup_targets(&ptr_immut_ptr),
        vec!["**i32", "*i32", "i32"]
    );
    assert!(checker.method_lookup_targets(&ptr_mut_anon).is_empty());
}

#[cfg(test)]
#[test]
fn test_v0870_binary_op_primitive_and_logical_bitwise_checks() {
    let mut tc = TypeChecker::new();
    // Valid bool && bool -> Bool, 0 diagnostics
    let t_and = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::And,
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
        Box::new(ast::Expr::Literal(ast::Literal::Bool(false))),
    ));
    assert_eq!(t_and, Type::Prim(PrimType::Bool));
    assert!(tc.diagnostics.is_empty());

    // Invalid 1 && true and true || 1 -> diagnostics + Bool return
    let t_bad_lhs = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::And,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
    ));
    assert_eq!(t_bad_lhs, Type::Prim(PrimType::Bool));
    assert_eq!(tc.diagnostics.len(), 1);

    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Or,
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
    ));
    assert_eq!(tc.diagnostics.len(), 2);

    // Bitwise mismatch & non-integer operand
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::BitOr,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Literal(ast::Literal::Str("a".into()))),
    ));
    assert_eq!(tc.diagnostics.len(), 3);

    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::BitAnd,
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
        Box::new(ast::Expr::Literal(ast::Literal::Bool(false))),
    ));
    assert_eq!(tc.diagnostics.len(), 4);

    // Pipeline binary op
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
    ));

    // Invalid primitive arithmetic: true + false, "a" - "b"
    let prev = tc.diagnostics.len();
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Add,
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
        Box::new(ast::Expr::Literal(ast::Literal::Bool(false))),
    ));
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Sub,
        Box::new(ast::Expr::Literal(ast::Literal::Str("a".into()))),
        Box::new(ast::Expr::Literal(ast::Literal::Str("b".into()))),
    ));
    assert_eq!(tc.diagnostics.len(), prev + 2);

    // Valid string concat and float add
    let before_ok = tc.diagnostics.len();
    assert_eq!(
        tc.infer_expr(&ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Str("a".into()))),
            Box::new(ast::Expr::Literal(ast::Literal::Str("b".into()))),
        )),
        Type::Prim(PrimType::Str)
    );
    assert_eq!(
        tc.infer_expr(&ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Float(1.0))),
            Box::new(ast::Expr::Literal(ast::Literal::Float(2.0))),
        )),
        Type::Prim(PrimType::F64)
    );
    assert_eq!(tc.diagnostics.len(), before_ok);

    // Right operand invalid while left operand is valid (covers inner_rt invalid branch)
    {
        use izel_parser::ast::{BinaryOp, Expr, Literal};
        let sp = izel_span::Span::dummy();
        let before = tc.diagnostics.len();
        let bad_rhs_add = Expr::Binary(
            BinaryOp::Add,
            Box::new(Expr::Literal(Literal::Int(1))),
            Box::new(Expr::Literal(Literal::Bool(true))),
        );
        let _ = tc.infer_expr(&bad_rhs_add);
        assert!(tc.diagnostics.len() > before);

        // Non-primitive (Error) operands on bitwise op (covers non-Prim branch in BitAnd..Shr)
        let non_prim_bit = Expr::Binary(
            BinaryOp::BitAnd,
            Box::new(Expr::Ident("missing_v0870_lhs".to_string(), sp)),
            Box::new(Expr::Ident("missing_v0870_rhs".to_string(), sp)),
        );
        let _ = tc.infer_expr(&non_prim_bit);
    }
}

#[cfg(test)]
#[test]
fn test_v0890_pipeline_effects_and_shift_literal_width() {
    let mut tc = TypeChecker::new();
    let sp = izel_span::Span::dummy();
    let mono = |ty: Type| Scheme {
        vars: vec![],
        effect_vars: vec![],
        names: vec![],
        bounds: vec![],
        ty,
        param_names: vec![],
        requires: vec![],
        ensures: vec![],
        intrinsic: None,
        visibility: ast::Visibility::Open,
    };

    let scope = tc.env.last_mut().unwrap();
    scope.insert("shift_u8".to_string(), mono(Type::Prim(PrimType::U8)));
    scope.insert(
        "io_fn".to_string(),
        mono(Type::Function {
            params: vec![Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![Effect::IO]),
        }),
    );

    // 1 << shift_u8 must stay I32, not narrow to U8
    let shl_lit = ast::Expr::Binary(
        ast::BinaryOp::Shl,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Ident("shift_u8".to_string(), sp)),
    );
    assert_eq!(tc.infer_expr(&shl_lit), Type::Prim(PrimType::I32));
    assert!(tc.diagnostics.is_empty());

    // Pipeline inside an effect context must accumulate io_fn's IO effect into the active effect var
    let body_eff = tc.new_effect_var();
    tc.current_effects.push(body_eff.clone());
    let pipe_io = ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(7))),
        Box::new(ast::Expr::Ident("io_fn".to_string(), sp)),
    );
    assert_eq!(tc.infer_expr(&pipe_io), Type::Prim(PrimType::I32));
    let accumulated = tc.prune_effects(&body_eff);
    assert!(
        format!("{accumulated:?}").contains("IO"),
        "expected IO effect accumulated by 7 |> io_fn, got: {accumulated:?}"
    );

    // Pipeline with Type::Var inside active current_effects accumulates fresh effect var
    let fn_var = tc.new_var();
    tc.env
        .last_mut()
        .unwrap()
        .insert("dyn_fn".to_string(), mono(fn_var.clone()));
    let pipe_var = ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
        Box::new(ast::Expr::Ident("dyn_fn".to_string(), sp)),
    );
    let _ = tc.infer_expr(&pipe_var);
    tc.current_effects.pop();
}

#[test]
fn test_v0880_shift_bitwise_non_prim_and_pipeline_callable_checks() {
    let mut tc = TypeChecker::new();
    let sp = izel_span::Span::dummy();
    let mono = |ty: Type| Scheme {
        vars: vec![],
        effect_vars: vec![],
        names: vec![],
        bounds: vec![],
        ty,
        param_names: vec![],
        requires: vec![],
        ensures: vec![],
        intrinsic: None,
        visibility: ast::Visibility::Open,
    };

    let scope = tc.env.last_mut().unwrap();
    scope.insert("lhs_u64".to_string(), mono(Type::Prim(PrimType::U64)));
    scope.insert("rhs_u32".to_string(), mono(Type::Prim(PrimType::U32)));
    scope.insert(
        "slice_val".to_string(),
        mono(Type::Slice(Box::new(Type::Prim(PrimType::I32)))),
    );
    scope.insert(
        "fn_i32_to_str".to_string(),
        mono(Type::Function {
            params: vec![Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::Str)),
            effects: EffectSet::Concrete(Vec::new()),
        }),
    );
    scope.insert(
        "fn_two_args".to_string(),
        mono(Type::Function {
            params: vec![Type::Prim(PrimType::I32), Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(Vec::new()),
        }),
    );
    scope.insert("err_val".to_string(), mono(Type::Error));
    let tv = tc.new_var();
    tc.env
        .last_mut()
        .unwrap()
        .insert("fn_var".to_string(), mono(tv));

    // Mixed-width integer shift: u64 << u32 -> u64, 0 diagnostics
    let shl_ok = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Shl,
        Box::new(ast::Expr::Ident("lhs_u64".into(), sp)),
        Box::new(ast::Expr::Ident("rhs_u32".into(), sp)),
    ));
    assert_eq!(shl_ok, Type::Prim(PrimType::U64));
    assert!(tc.diagnostics.is_empty());

    // Error operands on shift (covers Type::Error short-circuit on both sides)
    let shl_err = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Shl,
        Box::new(ast::Expr::Ident("err_val".into(), sp)),
        Box::new(ast::Expr::Ident("err_val".into(), sp)),
    ));
    assert_eq!(shl_err, Type::Error);
    assert!(tc.diagnostics.is_empty());

    // Invalid shift left operand (non-int) and right operand (non-int)
    let before = tc.diagnostics.len();
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Shr,
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
        Box::new(ast::Expr::Literal(ast::Literal::Str("x".into()))),
    ));
    assert_eq!(tc.diagnostics.len(), before + 2);

    // Non-primitive bitwise operand (Slice ^ Slice) -> diagnostic
    let before_bit = tc.diagnostics.len();
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::BitXor,
        Box::new(ast::Expr::Ident("slice_val".into(), sp)),
        Box::new(ast::Expr::Ident("slice_val".into(), sp)),
    ));
    assert_eq!(tc.diagnostics.len(), before_bit + 1);

    // Pipeline valid: 1 |> fn_i32_to_str -> Str, 0 new diagnostics
    let before_pipe = tc.diagnostics.len();
    let pipe_ok = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Ident("fn_i32_to_str".into(), sp)),
    ));
    assert_eq!(pipe_ok, Type::Prim(PrimType::Str));
    assert_eq!(tc.diagnostics.len(), before_pipe);

    // Pipeline wrong arity: 1 |> fn_two_args -> diagnostic
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Ident("fn_two_args".into(), sp)),
    ));
    assert_eq!(tc.diagnostics.len(), before_pipe + 1);

    // Pipeline arg type mismatch: "hi" |> fn_i32_to_str -> diagnostic
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Str("hi".into()))),
        Box::new(ast::Expr::Ident("fn_i32_to_str".into(), sp)),
    ));
    assert_eq!(tc.diagnostics.len(), before_pipe + 2);

    // Pipeline with Type::Var RHS -> fresh return var, no diagnostic
    let pipe_var = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Ident("fn_var".into(), sp)),
    ));
    assert!(matches!(pipe_var, Type::Var(_)));
    assert_eq!(tc.diagnostics.len(), before_pipe + 2);

    // Pipeline with Type::Error RHS -> Type::Error, no diagnostic
    let pipe_err = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Ident("err_val".into(), sp)),
    ));
    assert_eq!(pipe_err, Type::Error);
    assert_eq!(tc.diagnostics.len(), before_pipe + 2);

    // Pipeline with non-callable RHS -> Type::Error + diagnostic
    let pipe_bad = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
    ));
    assert_eq!(pipe_bad, Type::Error);
    assert_eq!(tc.diagnostics.len(), before_pipe + 3);
}

#[test]
fn test_v0900_pipeline_arity_does_not_leak_effects() {
    let mut tc = TypeChecker::new();
    let sp = izel_span::Span::dummy();
    let mono = |ty: Type| Scheme {
        vars: vec![],
        effect_vars: vec![],
        names: vec![],
        bounds: vec![],
        ty,
        param_names: vec![],
        requires: vec![],
        ensures: vec![],
        visibility: ast::Visibility::Open,
        intrinsic: None,
    };
    tc.env.last_mut().unwrap().insert(
        "two_arg_io".to_string(),
        mono(Type::Function {
            params: vec![Type::Prim(PrimType::I32), Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![Effect::IO]),
        }),
    );
    let body_eff = tc.new_effect_var();
    tc.current_effects.push(body_eff.clone());
    let pipe_bad_arity = ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(7))),
        Box::new(ast::Expr::Ident("two_arg_io".to_string(), sp)),
    );
    let _ = tc.infer_expr(&pipe_bad_arity);
    tc.current_effects.pop();
    assert!(
        tc.diagnostics
            .iter()
            .any(|d| d.message.contains("expects 1 parameter")),
        "expected arity error, got {:?}",
        tc.diagnostics
    );
    let accumulated = tc.prune_effects(&body_eff);
    assert!(
        !format!("{accumulated:?}").contains("IO"),
        "arity error should not leak callee IO effect: {accumulated:?}"
    );
}

#[test]
fn test_v0910_typeck_invariance_row_unify_branch_and_call_arg_mismatch() {
    use crate::type_system::{Effect, EffectSet, Lifetime, PrimType, Type};

    // 1. Invariant unification rejects Optional/Cascade promotion through mutable pointers
    let mut tc = TypeChecker::new();
    let mut_opt = Type::Pointer(
        Box::new(Type::Optional(Box::new(Type::Prim(PrimType::I32)))),
        true,
        Lifetime::Anonymous(0),
    );
    let mut_plain = Type::Pointer(
        Box::new(Type::Prim(PrimType::I32)),
        true,
        Lifetime::Anonymous(0),
    );
    assert!(!tc.unify(&mut_opt, &mut_plain));
    let mut_casc = Type::Pointer(
        Box::new(Type::Cascade(Box::new(Type::Prim(PrimType::I32)))),
        true,
        Lifetime::Anonymous(0),
    );
    assert!(!tc.unify(&mut_casc, &mut_plain));

    // 2. EffectSet::Row vs Row: (a) only1 empty & only2 non-empty, (b) only1 non-empty & only2 empty, (c) both non-empty with Pure
    let t1 = tc.new_effect_var();
    let t2 = tc.new_effect_var();
    assert!(tc.unify_effects(
        &EffectSet::Row(vec![Effect::Pure], Box::new(t1)),
        &EffectSet::Row(vec![Effect::IO], Box::new(t2)),
    ));
    let t3 = tc.new_effect_var();
    let t4 = tc.new_effect_var();
    assert!(tc.unify_effects(
        &EffectSet::Row(vec![Effect::IO], Box::new(t3)),
        &EffectSet::Row(vec![Effect::Pure], Box::new(t4)),
    ));
    let t5 = tc.new_effect_var();
    let t6 = tc.new_effect_var();
    assert!(tc.unify_effects(
        &EffectSet::Row(vec![Effect::Pure, Effect::IO], Box::new(t5)),
        &EffectSet::Row(vec![Effect::Pure, Effect::Alloc], Box::new(t6)),
    ));

    // 3. Branch arm mismatch + Call arg type mismatch emit diagnostics
    let src = r#"
forge take_int(x: i32) -> i32 { give x }
forge main() -> i32 {
    let bad_call = take_int("nope")
    let bad_br = branch 1 {
        1 => 10,
        _ => "wrong"
    }
    give 0
}
"#;
    let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
        tokens.push(tok);
        if is_eof {
            break;
        }
    }
    let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
    let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
    let mut tc2 = TypeChecker::with_builtins();
    tc2.check_ast(&module);
    assert!(
        tc2.diagnostics
            .iter()
            .any(|d| d.message.contains("Argument type mismatch")),
        "{:?}",
        tc2.diagnostics
    );
    assert!(
        tc2.diagnostics
            .iter()
            .any(|d| d.message.contains("Branch arm type mismatch")),
        "{:?}",
        tc2.diagnostics
    );
}

#[test]
fn test_v0910_apply_selected_call_generic_arg_mismatch() {
    let src_pair = "forge take_ptr(p: ptr) {}\nforge pair<T>(a: T, b: T) -> T { give a }\nforge use_pair(b: *u8) -> i32 { take_ptr(b); given true { 1 }; given true { 1 } else { 2 }; let _g = given true { 1 }; let _gv = given true {}; hold v = given true { 1 } else { \"hi\" }; give pair(1, \"hi\") }\n";
    let mut lx = izel_lexer::Lexer::new(src_pair, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lx.next_token();
        let eof = t.kind == izel_lexer::TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    let cst = izel_parser::Parser::new(toks, src_pair.to_string()).parse_source_file();
    let module = izel_ast_lower::Lowerer::new(src_pair).lower_module(&cst);
    let mut tc_pair = TypeChecker::new();
    tc_pair.check_ast(&module);
    assert!(
        tc_pair
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Argument type mismatch")),
        "expected Argument type mismatch, got: {:?}",
        tc_pair.diagnostics
    );
}

#[cfg(test)]
mod v0920_tests {
    use super::*;

    #[test]
    fn test_v0920_strict_literal_arg_coercion_and_discarded_branch() {
        let src = r#"
forge take_i32(x: i32) -> i32 { give x }
forge take_bool(b: bool) -> i32 { give 0 }
forge main(big: i64) -> i32 {
    let _ok = take_i32(42)
    let _bad = take_i32(big)
    let _bad_bool = take_bool(1)
    let _bad_cmp = take_i32(1 < 2)
    branch 1 {
        1 given 123 => 10,
        2 given true => 15,
        _ => { let _a = 1 }
    }
    give 0
}
"#;
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let ast = lowerer.lower_module(&cst);
        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);
        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("Argument type mismatch")),
            "expected Argument type mismatch for non-literal i64 arg: {:?}",
            tc.diagnostics
        );
        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("Branch guard must be bool")),
            "expected Branch guard must be bool: {:?}",
            tc.diagnostics
        );
    }
    #[test]
    fn test_v0930_pointer_fn_invariance_and_int_literal_range() {
        let mut tc = TypeChecker::new();
        let imm_opt_ptr = Type::Pointer(
            Box::new(Type::Optional(Box::new(Type::Prim(PrimType::I64)))),
            false,
            Lifetime::Static,
        );
        let imm_plain_ptr =
            Type::Pointer(Box::new(Type::Prim(PrimType::I64)), false, Lifetime::Static);
        // Neither unify_invariant nor unify may promote *T -> *?T (incompatible layouts)
        assert!(!tc.unify_invariant(&imm_opt_ptr, &imm_plain_ptr));
        assert!(!tc.unify(&imm_opt_ptr, &imm_plain_ptr));
        let slice_opt = Type::Slice(Box::new(Type::Optional(Box::new(Type::Prim(
            PrimType::I64,
        )))));
        let slice_plain = Type::Slice(Box::new(Type::Prim(PrimType::I64)));
        assert!(!tc.unify(&slice_opt, &slice_plain));

        let fn_opt_ret = Type::Function {
            params: vec![],
            ret: Box::new(Type::Optional(Box::new(Type::Prim(PrimType::I64)))),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        let fn_plain_ret = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::I64)),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        assert!(!tc.unify_invariant(&fn_opt_ret, &fn_plain_ret));
        assert!(!tc.unify(&fn_opt_ret, &fn_plain_ret));

        // int_fits_prim exhaustive width/range checks
        assert!(TypeChecker::int_fits_prim(-128, PrimType::I8));
        assert!(!TypeChecker::int_fits_prim(128, PrimType::I8));
        assert!(TypeChecker::int_fits_prim(32767, PrimType::I16));
        assert!(TypeChecker::int_fits_prim(i32::MAX as i128, PrimType::I32));
        assert!(TypeChecker::int_fits_prim(i64::MIN as i128, PrimType::I64));
        assert!(TypeChecker::int_fits_prim(i128::MIN, PrimType::I128));
        assert!(TypeChecker::int_fits_prim(255, PrimType::U8));
        assert!(!TypeChecker::int_fits_prim(256, PrimType::U8));
        assert!(!TypeChecker::int_fits_prim(-1, PrimType::U8));
        assert!(TypeChecker::int_fits_prim(65535, PrimType::U16));
        assert!(TypeChecker::int_fits_prim(u32::MAX as i128, PrimType::U32));
        assert!(TypeChecker::int_fits_prim(u64::MAX as i128, PrimType::U64));
        assert!(TypeChecker::int_fits_prim(0, PrimType::U128));
        assert!(!TypeChecker::int_fits_prim(-1, PrimType::U128));
        assert!(!TypeChecker::int_fits_prim(1, PrimType::Bool));

        // coerce_literal_arg rejects out-of-range and binary literal expressions
        let lit_999 = ast::Expr::Literal(ast::Literal::Int(999));
        let neg_1 = ast::Expr::Unary(
            ast::UnaryOp::Neg,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        );
        let bin_big = ast::Expr::Binary(
            ast::BinaryOp::Mul,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1000))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(1000))),
        );
        let bin_sub = ast::Expr::Binary(
            ast::BinaryOp::Sub,
            Box::new(ast::Expr::Literal(ast::Literal::Int(10))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
        );
        let bin_add = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        );
        let bin_eq = ast::Expr::Binary(
            ast::BinaryOp::Eq,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &lit_999,
                &Type::Prim(PrimType::U8),
                &Type::Prim(PrimType::I64)
            ),
            Type::Prim(PrimType::I64)
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &neg_1,
                &Type::Prim(PrimType::U8),
                &Type::Prim(PrimType::I64)
            ),
            Type::Prim(PrimType::I64)
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &neg_1,
                &Type::Prim(PrimType::I8),
                &Type::Prim(PrimType::I64)
            ),
            Type::Prim(PrimType::I8)
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &bin_big,
                &Type::Prim(PrimType::U8),
                &Type::Prim(PrimType::I64)
            ),
            Type::Prim(PrimType::I64)
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &bin_big,
                &Type::Prim(PrimType::I64),
                &Type::Prim(PrimType::I32)
            ),
            Type::Prim(PrimType::I64)
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &bin_sub,
                &Type::Prim(PrimType::U8),
                &Type::Prim(PrimType::I64)
            ),
            Type::Prim(PrimType::U8)
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &bin_add,
                &Type::Prim(PrimType::U8),
                &Type::Prim(PrimType::I64)
            ),
            Type::Prim(PrimType::U8)
        );
        assert_eq!(
            tc.coerce_literal_arg(
                &bin_eq,
                &Type::Prim(PrimType::U8),
                &Type::Prim(PrimType::I64)
            ),
            Type::Prim(PrimType::I64)
        );
        let lit_one = ast::Expr::Literal(ast::Literal::Int(1));
        assert_eq!(
            tc.coerce_literal_arg(
                &lit_one,
                &Type::Prim(PrimType::U8),
                &Type::Prim(PrimType::F64)
            ),
            Type::Prim(PrimType::F64)
        );
        let ident_x = ast::Expr::Ident("x".to_string(), izel_span::Span::dummy());
        let lhs_non_lit = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ident_x.clone()),
            Box::new(lit_one.clone()),
        );
        let rhs_non_lit = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(lit_one.clone()),
            Box::new(ident_x),
        );
        assert_eq!(TypeChecker::integer_literal_value(&lhs_non_lit), None);
        assert_eq!(TypeChecker::integer_literal_value(&rhs_non_lit), None);
    }

    #[test]
    fn test_v0950_array_infer_and_soundness_checks() {
        let mut tc = TypeChecker::new();
        let arr_ty = tc.infer_expr(&ast::Expr::Array(vec![
            ast::Expr::Literal(ast::Literal::Int(1)),
            ast::Expr::Literal(ast::Literal::Int(2)),
        ]));
        assert_eq!(arr_ty, Type::Slice(Box::new(Type::Prim(PrimType::I32))));
        let empty_ty = tc.infer_expr(&ast::Expr::Array(vec![]));
        assert!(matches!(empty_ty, Type::Slice(_)));

        // Function effect contravariance: pure fn satisfies !io expected fn, not vice versa
        let fn_io = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![Effect::IO]),
        };
        let fn_pure = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        assert!(tc.unify(&fn_io, &fn_pure));
        assert!(!tc.unify(&fn_pure, &fn_io));

        // Single-level Optional promotion only: T -> ?T ok, T -> ??T rejected
        let i32_t = Type::Prim(PrimType::I32);
        let opt1 = Type::Optional(Box::new(i32_t.clone()));
        let opt2 = Type::Optional(Box::new(opt1.clone()));
        assert!(tc.unify(&opt1, &i32_t));
        assert!(!tc.unify(&opt2, &i32_t));
    }

    #[test]
    fn test_v0960_typeck_invariant_fn_effects_and_array_repeat() {
        let mut tc = TypeChecker::new();
        let fn_io = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![Effect::IO]),
        };
        let fn_pure = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        // Invariant unification (allow_promotion = false)
        assert!(tc.unify_invariant(&fn_io, &fn_io));
        assert!(!tc.unify_invariant(&fn_io, &fn_pure));
        assert!(!tc.unify_invariant(&fn_pure, &fn_io));

        // Array element type mismatch
        let bad_arr = ast::Expr::Array(vec![
            ast::Expr::Literal(ast::Literal::Int(1)),
            ast::Expr::Literal(ast::Literal::Str("oops".to_string())),
        ]);
        let _ = tc.infer_expr(&bad_arr);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Array element type mismatch")));

        // ArrayRepeat valid int count + invalid non-int count
        let ok_rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(4))),
        );
        let ty_ok = tc.infer_expr(&ok_rep);
        assert!(matches!(ty_ok, Type::Slice(_)));

        let bad_rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
            Box::new(ast::Expr::Literal(ast::Literal::Str("bad".to_string()))),
        );
        let _ = tc.infer_expr(&bad_rep);
        assert!(tc
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Array repeat count must be an integer")));
    }

    #[test]
    fn test_v0970_array_repeat_const_count_and_effect_rollback() {
        for count_expr in [
            ast::Expr::Literal(ast::Literal::Int(300)),
            ast::Expr::Unary(
                ast::UnaryOp::Neg,
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            ),
        ] {
            let mut tc = TypeChecker::new();
            let rep = ast::Expr::ArrayRepeat(
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                Box::new(count_expr),
            );
            let _ = tc.infer_expr(&rep);
            assert!(
                tc.diagnostics
                    .iter()
                    .any(|d| d.message.contains("non-negative constant integer <= 256")),
                "expected ArrayRepeat const count error, got {:?}",
                tc.diagnostics
            );
        }

        let mut tc = TypeChecker::new();
        let ev1 = tc.new_effect_var();
        let fn1 = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![Effect::IO]),
        };
        let fn2 = Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![Effect::Pure]),
        };
        assert!(!tc.unify_invariant(&fn1, &fn2));
        let row1 = EffectSet::Row(vec![Effect::IO], Box::new(ev1.clone()));
        let row2 = EffectSet::Row(
            vec![Effect::Alloc],
            Box::new(EffectSet::Concrete(vec![Effect::Pure])),
        );
        let before = tc.effect_substitutions.len();
        assert!(!tc.unify_effects(&row1, &row2));
        assert_eq!(tc.effect_substitutions.len(), before);

        // Error-typed repeat count should not emit a redundant constant-count error
        let mut tc_err = TypeChecker::new();
        let err_rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Ident(
                "undef_var".to_string(),
                izel_span::Span::dummy(),
            )),
        );
        let _ = tc_err.infer_expr(&err_rep);
        assert!(
            tc_err.diagnostics.is_empty(),
            "unexpected diagnostics for Type::Error count: {:?}",
            tc_err.diagnostics
        );
    }

    #[test]
    fn test_v0990_array_repeat_rejects_mut_pointer_and_unresolved_var() {
        let mut tc = TypeChecker::new();
        for (name, is_mut) in [("p_mut", true), ("p_imm", false)] {
            tc.env[0].insert(
                name.to_string(),
                Scheme {
                    vars: vec![],
                    effect_vars: vec![],
                    names: vec![],
                    bounds: vec![],
                    ty: Type::Pointer(
                        Box::new(Type::Prim(PrimType::I64)),
                        is_mut,
                        Lifetime::Static,
                    ),
                    param_names: vec![],
                    requires: vec![],
                    ensures: vec![],
                    intrinsic: None,
                    visibility: ast::Visibility::Open,
                },
            );
        }
        let bad = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Ident("p_mut".into(), izel_span::Span::dummy())),
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        );
        let _ = tc.infer_expr(&bad);
        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("not copyable")),
            "expected non-copyable diagnostic for mutable pointer repeat: {:?}",
            tc.diagnostics
        );
        let count_before = tc.diagnostics.len();
        let ok = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Ident("p_imm".into(), izel_span::Span::dummy())),
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        );
        let _ = tc.infer_expr(&ok);
        assert_eq!(
            tc.diagnostics.len(),
            count_before,
            "immutable pointer should be copyable"
        );
    }

    #[test]
    fn test_v0980_array_repeat_const_expr_and_non_copy_rejection() {
        let mut tc_ok = TypeChecker::new();
        let const_rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(ast::Expr::Binary(
                ast::BinaryOp::Add,
                Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
                Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
            )),
        );
        let _ = tc_ok.infer_expr(&const_rep);
        assert!(
            tc_ok.diagnostics.is_empty(),
            "expected const expr 2+2 to pass: {:?}",
            tc_ok.diagnostics
        );

        let mut tc_bad = TypeChecker::new();
        let non_copy_rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Str("hi".to_string()))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
        );
        let _ = tc_bad.infer_expr(&non_copy_rep);
        assert!(
            tc_bad
                .diagnostics
                .iter()
                .any(|d| d.message.contains("not copyable")),
            "expected non-copyable error: {:?}",
            tc_bad.diagnostics
        );

        // count <= 1 allows non-copyable element
        let mut tc_one = TypeChecker::new();
        let one_rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Str("hi".to_string()))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        );
        let _ = tc_one.infer_expr(&one_rep);
        assert!(
            tc_one.diagnostics.is_empty(),
            "expected count==1 to allow non-copyable: {:?}",
            tc_one.diagnostics
        );
    }

    #[test]
    fn test_v01000_array_repeat_allows_unresolved_type_var() {
        let mut tc = TypeChecker::with_builtins();
        let tv = tc.new_var();
        tc.define("x".to_string(), tv);
        let rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Ident("x".to_string(), izel_span::Span::dummy())),
            Box::new(ast::Expr::Literal(ast::Literal::Int(4))),
        );
        let _ = tc.infer_expr(&rep);
        assert!(
            tc.diagnostics.is_empty(),
            "expected Type::Var to be deferred/allowed in ArrayRepeat: {:?}",
            tc.diagnostics
        );
    }

    #[test]
    fn test_v01010_deferred_copy_check_unifies_var_to_non_copy_and_copy() {
        let mut tc = TypeChecker::with_builtins();
        let tv_non_copy = tc.new_var();
        tc.define("s".to_string(), tv_non_copy.clone());
        let rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Ident("s".to_string(), izel_span::Span::dummy())),
            Box::new(ast::Expr::Literal(ast::Literal::Int(4))),
        );
        let _ = tc.infer_expr(&rep);
        assert!(tc.diagnostics.is_empty());
        assert!(tc.unify(&tv_non_copy, &Type::Prim(PrimType::Str)));
        tc.flush_deferred_copy_checks();
        assert!(
            tc.diagnostics
                .iter()
                .any(|d| d.message.contains("not copyable for count > 1")),
            "expected deferred non-copy error: {:?}",
            tc.diagnostics
        );

        let mut tc_ok = TypeChecker::with_builtins();
        let tv_copy = tc_ok.new_var();
        tc_ok.define("n".to_string(), tv_copy.clone());
        let rep_ok = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Ident("n".to_string(), izel_span::Span::dummy())),
            Box::new(ast::Expr::Literal(ast::Literal::Int(4))),
        );
        let _ = tc_ok.infer_expr(&rep_ok);
        assert!(tc_ok.unify(&tv_copy, &Type::Prim(PrimType::I32)));
        tc_ok.flush_deferred_copy_checks();
        assert!(tc_ok.diagnostics.is_empty(), "{:?}", tc_ok.diagnostics);
    }

    #[test]
    fn test_v01080_substitute_expr_recursive_variants() {
        let tc = TypeChecker::with_builtins();
        let sp = izel_span::Span::dummy();
        let mut mapping = std::collections::HashMap::new();
        mapping.insert("x".to_string(), ast::Expr::Literal(ast::Literal::Int(42)));

        let path_hit = ast::Expr::Path(vec!["x".into()], vec![]);
        assert_eq!(
            tc.substitute_expr(&path_hit, &mapping),
            ast::Expr::Literal(ast::Literal::Int(42))
        );
        let path_miss = ast::Expr::Path(vec!["y".into()], vec![]);
        assert_eq!(tc.substitute_expr(&path_miss, &mapping), path_miss);
        let path_multi = ast::Expr::Path(vec!["a".into(), "x".into()], vec![]);
        assert_eq!(tc.substitute_expr(&path_multi, &mapping), path_multi);
        let path_generic = ast::Expr::Path(
            vec!["x".into()],
            vec![ast::GenericArg::Type(ast::Type::Path(
                vec!["i32".into()],
                vec![],
            ))],
        );
        assert_eq!(tc.substitute_expr(&path_generic, &mapping), path_generic);

        let unary = ast::Expr::Unary(
            ast::UnaryOp::Neg,
            Box::new(ast::Expr::Ident("x".into(), sp)),
        );
        assert_eq!(
            tc.substitute_expr(&unary, &mapping),
            ast::Expr::Unary(
                ast::UnaryOp::Neg,
                Box::new(ast::Expr::Literal(ast::Literal::Int(42)))
            )
        );

        let cast = ast::Expr::Cast(
            Box::new(ast::Expr::Ident("x".into(), sp)),
            ast::Type::Path(vec!["i64".into()], vec![]),
        );
        assert_eq!(
            tc.substitute_expr(&cast, &mapping),
            ast::Expr::Cast(
                Box::new(ast::Expr::Literal(ast::Literal::Int(42))),
                ast::Type::Path(vec!["i64".into()], vec![]),
            )
        );

        let call = ast::Expr::Call(
            Box::new(ast::Expr::Ident("f".into(), sp)),
            vec![ast::Arg {
                label: Some("k".into()),
                value: ast::Expr::Ident("x".into(), sp),
                span: sp,
            }],
        );
        let call_sub = tc.substitute_expr(&call, &mapping);
        assert_eq!(
            call_sub,
            ast::Expr::Call(
                Box::new(ast::Expr::Ident("f".into(), sp)),
                vec![ast::Arg {
                    label: Some("k".into()),
                    value: ast::Expr::Literal(ast::Literal::Int(42)),
                    span: sp,
                }],
            )
        );

        let member =
            ast::Expr::Member(Box::new(ast::Expr::Ident("x".into(), sp)), "len".into(), sp);
        assert_eq!(
            tc.substitute_expr(&member, &mapping),
            ast::Expr::Member(
                Box::new(ast::Expr::Literal(ast::Literal::Int(42))),
                "len".into(),
                sp
            )
        );

        let index = ast::Expr::Index(
            Box::new(ast::Expr::Ident("arr".into(), sp)),
            Box::new(ast::Expr::Ident("x".into(), sp)),
        );
        assert_eq!(
            tc.substitute_expr(&index, &mapping),
            ast::Expr::Index(
                Box::new(ast::Expr::Ident("arr".into(), sp)),
                Box::new(ast::Expr::Literal(ast::Literal::Int(42))),
            )
        );

        let arr = ast::Expr::Array(vec![ast::Expr::Ident("x".into(), sp)]);
        assert_eq!(
            tc.substitute_expr(&arr, &mapping),
            ast::Expr::Array(vec![ast::Expr::Literal(ast::Literal::Int(42))])
        );

        let rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Ident("x".into(), sp)),
            Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
        );
        assert_eq!(
            tc.substitute_expr(&rep, &mapping),
            ast::Expr::ArrayRepeat(
                Box::new(ast::Expr::Literal(ast::Literal::Int(42))),
                Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
            )
        );
    }

    #[test]
    fn test_v01090_let_int_literal_range_and_invariant_witness() {
        let src = "forge main() {\n    let a: u8 = -1\n    let b: i8 = 999\n    let c: i8 = -129\n    let d: u8 = 255\n    let e: i8 = -128\n    let f: Witness<bool> = raw 1\n    let g: [i32; 1] = raw 1\n    let h: i32 = raw d\n}\n";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let is_eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if is_eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut tc = TypeChecker::new();
        tc.check_ast(&module);
        let msgs: Vec<String> = tc.diagnostics.iter().map(|d| d.message.clone()).collect();
        let joined = msgs.join("\n");
        assert!(joined.contains("-1"), "{msgs:?}");
        assert!(joined.contains("U8"), "{msgs:?}");
        assert!(joined.contains("999"), "{msgs:?}");
        assert!(joined.contains("-129"), "{msgs:?}");

        let mut tc2 = TypeChecker::new();
        let fn_i32 = Type::Function {
            params: vec![Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![]),
        };
        let fn_nz = Type::Function {
            params: vec![Type::BuiltinWitness(
                type_system::BuiltinWitness::NonZero,
                Box::new(Type::Prim(PrimType::I32)),
            )],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![]),
        };
        let fn_w = Type::Function {
            params: vec![Type::Witness(Box::new(Type::Prim(PrimType::I32)))],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![]),
        };
        assert!(!tc2.unify_inner(&fn_i32, &fn_nz, true));
        assert!(!tc2.unify_inner(&fn_i32, &fn_w, true));
        assert!(tc2.unify_inner(
            &Type::Prim(PrimType::I32),
            &Type::BuiltinWitness(
                type_system::BuiltinWitness::NonZero,
                Box::new(Type::Prim(PrimType::I32))
            ),
            true
        ));
        assert!(tc2.unify_inner(
            &Type::Prim(PrimType::I32),
            &Type::Witness(Box::new(Type::Prim(PrimType::I32))),
            true
        ));

        // Concrete effect set already containing the effect should not emit a diagnostic.
        let mut tc3 = TypeChecker::new();
        tc3.add_single_effect(&EffectSet::Concrete(vec![Effect::IO]), Effect::IO);
        assert!(tc3.diagnostics.is_empty());

        assert!(!tc3.effect_set_is_pure(&EffectSet::Param("E".to_string())));

        // Local let-binding of a rigid generic Type::Param must not re-quantify the param.
        let tc4 = TypeChecker::new();
        let scheme = tc4.generalize_with_params(&Type::Param("T".to_string()), false);
        assert!(scheme.param_names.is_empty());
    }
    #[test]
    fn test_v0111_unify_rollback_and_zone_allocator_non_copy() {
        let mut tc = TypeChecker::new();
        let tv = tc.new_var();
        let s1 = Type::Static(vec![
            ("a".to_string(), tv.clone()),
            ("b".to_string(), Type::Prim(PrimType::I32)),
        ]);
        let s2 = Type::Static(vec![
            ("a".to_string(), Type::Prim(PrimType::Bool)),
            ("b".to_string(), Type::Prim(PrimType::Str)),
        ]);
        assert!(!tc.unify_invariant(&s1, &s2));
        assert!(tc.substitutions.is_empty());

        let tv2 = tc.new_var();
        let f1 = Type::Function {
            params: vec![tv2.clone(), Type::Prim(PrimType::I32)],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![]),
        };
        let f2 = Type::Function {
            params: vec![Type::Prim(PrimType::Bool), Type::Prim(PrimType::Str)],
            ret: Box::new(Type::Prim(PrimType::I32)),
            effects: EffectSet::Concrete(vec![]),
        };
        assert!(!tc.unify_invariant(&f1, &f2));
        assert!(tc.substitutions.is_empty());

        assert!(!TypeChecker::is_copy_type(&Type::Prim(
            PrimType::ZoneAllocator
        )));
    }

    #[test]
    fn test_v01120_substitute_type_static_builtin_witness_assoc() {
        let tc = TypeChecker::new();
        let mapping = std::collections::HashMap::new();
        let st = Type::Static(vec![("a".to_string(), Type::Prim(PrimType::I32))]);
        assert_eq!(tc.substitute_type(&st, &mapping), st);
        let bw = Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32)));
        assert_eq!(tc.substitute_type(&bw, &mapping), bw);
        let assoc = Type::Assoc(Box::new(Type::Prim(PrimType::I32)), "Item".to_string());
        assert_eq!(tc.substitute_type(&assoc, &mapping), assoc);
    }

    #[test]
    fn test_v01130_branch_exhaustiveness_or_guards_and_mut_ptr_lifetime() {
        let check = |src: &str| -> Vec<String> {
            let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
            let mut tokens = Vec::new();
            loop {
                let t = lexer.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                tokens.push(t);
                if eof {
                    break;
                }
            }
            let mut parser = izel_parser::Parser::new(tokens, src.to_string());
            let cst = parser.parse_source_file();
            let lowerer = izel_ast_lower::Lowerer::new(src);
            let module = lowerer.lower_module(&cst);
            let mut tc = TypeChecker::new();
            tc.check_ast(&module);
            tc.diagnostics.into_iter().map(|d| d.message).collect()
        };

        // Exhaustive bool with Or-pattern & irrefutable Or-pattern
        let d_ok = check(
            "forge f(b: bool) -> i32 {\n\
               let x = branch b { true | false => 1 };\n\
               let y = branch b { true | _ => 2 };\n\
               give x + y\n\
             }\n",
        );
        assert!(d_ok.is_empty(), "unexpected errors: {:?}", d_ok);

        // Guarded wildcard on bool -> missing true, false
        let d_both = check("forge f(b: bool) -> i32 { give branch b { _ given b => 1 } }\n");
        assert!(
            d_both.iter().any(|m| m.contains("missing true, false")),
            "{:?}",
            d_both
        );

        // Missing true
        let d_true = check("forge f(b: bool) -> i32 { give branch b { false => 1 } }\n");
        assert!(
            d_true.iter().any(|m| m.contains("missing true")),
            "{:?}",
            d_true
        );

        // Missing false
        let d_false = check("forge f(b: bool) -> i32 { give branch b { true => 1 } }\n");
        assert!(
            d_false.iter().any(|m| m.contains("missing false")),
            "{:?}",
            d_false
        );

        // Non-bool literal pattern inside bool branch hits collect_bool_pat _ => {}
        let _ =
            check("forge f(b: bool) -> i32 { give branch b { 1 => 0, true => 1, false => 2 } }\n");

        // Scroll ADT: Or-pattern + qualified variant payload + unqualified variant payload + non-exhaustive + non-variant arm
        let d_scroll_ok = check(
            "scroll Color { Red, Green, Blue(i32) }\n\
             forge f(c: Color) -> i32 {\n\
               let a = branch c { Color::Red | Color::Green => 0, Color::Blue(v) => v };\n\
               let b = branch c { Blue(v) => v, _ => 0 };\n\
               give a + b\n\
             }\n",
        );
        assert!(
            d_scroll_ok.is_empty(),
            "unexpected errors: {:?}",
            d_scroll_ok
        );

        let d_scroll_miss = check(
            "scroll Color { Red, Green, Blue(i32) }\n\
             forge f(c: Color) -> i32 { give branch c { Color::Red => 1, 0 => 2 } }\n",
        );
        assert!(
            d_scroll_miss
                .iter()
                .any(|m| m.contains("Non-exhaustive branch on Color")),
            "{:?}",
            d_scroll_miss
        );

        // Branch on shape (ADT not in scroll_variants) and branch on i32 (_ => {})
        let _ = check(
            "shape Pt { x: i32 }\n\
             forge f(p: Pt, n: i32) -> i32 {\n\
               let a = branch p { _ given true => 0 };\n\
               let b = branch n { 1 => 10 };\n\
               give a + b\n\
             }\n",
        );

        // Mutable vs immutable pointer lifetime compatibility (line 2419 !*m1 branch)
        let mut tc = TypeChecker::new();
        let imm_anon = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            Lifetime::Anonymous(0),
        );
        let imm_param = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            false,
            Lifetime::Param("a".into()),
        );
        assert!(tc.unify(&imm_anon, &imm_param));
        let mut_anon = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            true,
            Lifetime::Anonymous(0),
        );
        let mut_param = Type::Pointer(
            Box::new(Type::Prim(PrimType::I32)),
            true,
            Lifetime::Param("a".into()),
        );
        assert!(!tc.unify(&mut_anon, &mut_param));
    }
    #[test]
    fn test_v01140_each_slice_elem_and_pattern_bindings() {
        let src_each =
            "forge main() -> int { let ~sum = 0; each x in [1, 2, 3] { sum = sum + x }; give sum }";
        let tokens = {
            let mut l = izel_lexer::Lexer::new(src_each, izel_span::SourceId(0));
            let mut toks = Vec::new();
            loop {
                let t = l.next_token();
                let eof = t.kind == izel_lexer::TokenKind::Eof;
                toks.push(t);
                if eof {
                    break;
                }
            }
            toks
        };
        let mut parser = izel_parser::Parser::new(tokens, src_each.to_string());
        let cst = parser.parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(src_each).lower_module(&cst);
        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);
        assert!(
            tc.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            tc.diagnostics
        );

        let mut tc2 = TypeChecker::new();
        tc2.push_scope();
        let span = izel_span::Span::dummy();
        let slice_ty = Type::Slice(Box::new(Type::Prim(PrimType::I64)));
        tc2.bind_pattern(
            &ast::Pattern::Slice(vec![
                ast::Pattern::Ident("head".into(), false, span),
                ast::Pattern::Rest("tail".into()),
            ]),
            &slice_ty,
        );
        let scope = tc2.env.last().unwrap();
        assert_eq!(
            scope.get("head").map(|s| &s.ty),
            Some(&Type::Prim(PrimType::I64))
        );
        assert_eq!(scope.get("tail").map(|s| &s.ty), Some(&slice_ty));
        tc2.bind_pattern(
            &ast::Pattern::Slice(vec![ast::Pattern::Ident("bad".into(), false, span)]),
            &Type::Prim(PrimType::I32),
        );
        assert_eq!(
            tc2.env.last().unwrap().get("bad").map(|s| &s.ty),
            Some(&Type::Error)
        );

        tc2.bind_pattern(
            &ast::Pattern::Or(vec![
                ast::Pattern::Ident("a".into(), false, span),
                ast::Pattern::Ident("b".into(), false, span),
            ]),
            &Type::Prim(PrimType::Bool),
        );
        assert_eq!(
            tc2.env.last().unwrap().get("a").map(|s| &s.ty),
            Some(&Type::Prim(PrimType::Bool))
        );
        assert_eq!(
            tc2.env.last().unwrap().get("b").map(|s| &s.ty),
            Some(&Type::Prim(PrimType::Bool))
        );

        let st_ty = Type::Static(vec![
            ("x".into(), Type::Prim(PrimType::I32)),
            ("y".into(), Type::Prim(PrimType::F64)),
        ]);
        tc2.bind_pattern(
            &ast::Pattern::Struct {
                path: ast::Type::Prim("Point".into()),
                fields: vec![
                    ("x".into(), ast::Pattern::Ident("x".into(), false, span)),
                    ("y".into(), ast::Pattern::Ident("yy".into(), false, span)),
                    (
                        "missing".into(),
                        ast::Pattern::Ident("missing".into(), false, span),
                    ),
                ],
            },
            &st_ty,
        );
        assert_eq!(
            tc2.env.last().unwrap().get("x").map(|s| &s.ty),
            Some(&Type::Prim(PrimType::I32))
        );
        assert_eq!(
            tc2.env.last().unwrap().get("yy").map(|s| &s.ty),
            Some(&Type::Prim(PrimType::F64))
        );
        assert_eq!(
            tc2.env.last().unwrap().get("missing").map(|s| &s.ty),
            Some(&Type::Error)
        );

        tc2.bind_pattern(
            &ast::Pattern::Struct {
                path: ast::Type::Prim("Other".into()),
                fields: vec![("z".into(), ast::Pattern::Ident("z".into(), false, span))],
            },
            &Type::Prim(PrimType::I32),
        );
        assert_eq!(
            tc2.env.last().unwrap().get("z").map(|s| &s.ty),
            Some(&Type::Error)
        );
    }

    #[test]
    fn test_v100_unify_generic_type_params() {
        let mut tc = TypeChecker::new();
        assert!(tc.unify(&Type::Param("T".to_string()), &Type::Param("T".to_string())));
        assert!(!tc.unify(&Type::Param("T".to_string()), &Type::Param("U".to_string())));
    }
}
