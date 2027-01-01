use std::collections::{HashMap, VecDeque};

use izel_parser::ast::{
    self, BinaryOp, Block, Expr, Item, Literal, Module, Pattern, Stmt, Type, UnaryOp,
};
use wasm_bindgen::prelude::*;

const MAX_STEPS: usize = 250_000;
const MAX_CALL_DEPTH: usize = 128;

const STD_STR_SRC: &str = include_str!("../../../../std/str.iz");
const STD_PATH_SRC: &str = include_str!("../../../../std/path.iz");
const STD_HASH_SRC: &str = include_str!("../../../../std/hash.iz");
const STD_JSON_SRC: &str = include_str!("../../../../std/json.iz");
const STD_BYTES_SRC: &str = include_str!("../../../../std/bytes.iz");
const STD_CSV_SRC: &str = include_str!("../../../../std/csv.iz");
const STD_BASE64_SRC: &str = include_str!("../../../../std/base64.iz");
const STD_URL_SRC: &str = include_str!("../../../../std/url.iz");
const STD_SEMVER_SRC: &str = include_str!("../../../../std/semver.iz");
const STD_UUID_SRC: &str = include_str!("../../../../std/uuid.iz");
const STD_TOML_SRC: &str = include_str!("../../../../std/toml.iz");
const STD_GLOB_SRC: &str = include_str!("../../../../std/glob.iz");
const STD_DATETIME_SRC: &str = include_str!("../../../../std/datetime.iz");
const STD_IP_SRC: &str = include_str!("../../../../std/ip.iz");
const STD_REGEX_SRC: &str = include_str!("../../../../std/regex.iz");
const STD_CRYPTO_SRC: &str = include_str!("../../../../std/crypto.iz");
const STD_ARGS_SRC: &str = include_str!("../../../../std/args.iz");
const STD_PROCESS_SRC: &str = include_str!("../../../../std/process.iz");
const STD_NET_SRC: &str = include_str!("../../../../std/net.iz");
const STD_SYNC_SRC: &str = include_str!("../../../../std/sync.iz");
const STD_THREAD_SRC: &str = include_str!("../../../../std/thread.iz");

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Int(i128),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    Bool(bool),
    Nil,
    Witness,
    Vec(Vec<Value>),
    Struct {
        name: String,
        fields: HashMap<String, Value>,
    },
}

impl Value {
    fn display_text(&self) -> String {
        match self {
            Value::Int(n) => n.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Str(s) => s.clone(),
            Value::Bytes(bytes) => format_bytes_literal(bytes),
            Value::Bool(b) => b.to_string(),
            Value::Nil => "nil".to_string(),
            Value::Witness => "Witness".to_string(),
            Value::Vec(items) => {
                let parts: Vec<String> = items.iter().map(Value::display_text).collect();
                format!("[{}]", parts.join(", "))
            }
            Value::Struct { name, fields } => {
                let mut keys: Vec<&String> = fields.keys().collect();
                keys.sort();
                let parts: Vec<String> = keys
                    .into_iter()
                    .map(|k| format!("{}: {}", k, fields[k].display_text()))
                    .collect();
                format!("{} {{ {} }}", name, parts.join(", "))
            }
        }
    }

    fn as_bool(&self) -> Result<bool, String> {
        match self {
            Value::Bool(b) => Ok(*b),
            Value::Int(n) => Ok(*n != 0),
            _ => Err(format!(
                "expected boolean condition, got {}",
                self.display_text()
            )),
        }
    }

    fn as_int(&self) -> Result<i128, String> {
        match self {
            Value::Int(n) => Ok(*n),
            _ => Err(format!("expected integer, got {}", self.display_text())),
        }
    }
}

enum ControlFlow {
    Value(Value),
    Return(Value),
    Break,
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntWidth {
    I32,
    I64,
    I128,
}

impl IntWidth {
    fn for_forge(forge: &ast::Forge) -> Self {
        let mut width = IntWidth::I32;
        let check_ty = |ty: &Type, current: &mut IntWidth| {
            let name = type_name(ty);
            match name.as_str() {
                "i128" | "u128" => *current = IntWidth::I128,
                "i64" | "u64" | "isize" | "usize" if *current == IntWidth::I32 => {
                    *current = IntWidth::I64;
                }
                _ => {}
            }
        };
        for param in &forge.params {
            check_ty(&param.ty, &mut width);
        }
        check_ty(&forge.ret_type, &mut width);
        width
    }

    fn wrap(self, n: i128) -> i128 {
        match self {
            IntWidth::I32 => (n as i32) as i128,
            IntWidth::I64 => (n as i64) as i128,
            IntWidth::I128 => n,
        }
    }

    fn wrapping_neg(self, n: i128) -> i128 {
        match self {
            IntWidth::I32 => (n as i32).wrapping_neg() as i128,
            IntWidth::I64 => (n as i64).wrapping_neg() as i128,
            IntWidth::I128 => n.wrapping_neg(),
        }
    }

    fn bit_not(self, n: i128) -> i128 {
        match self {
            IntWidth::I32 => (!(n as i32)) as i128,
            IntWidth::I64 => (!(n as i64)) as i128,
            IntWidth::I128 => !n,
        }
    }

    fn wrapping_add(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => (a as i32).wrapping_add(b as i32) as i128,
            IntWidth::I64 => (a as i64).wrapping_add(b as i64) as i128,
            IntWidth::I128 => a.wrapping_add(b),
        }
    }

    fn wrapping_sub(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => (a as i32).wrapping_sub(b as i32) as i128,
            IntWidth::I64 => (a as i64).wrapping_sub(b as i64) as i128,
            IntWidth::I128 => a.wrapping_sub(b),
        }
    }

    fn wrapping_mul(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => (a as i32).wrapping_mul(b as i32) as i128,
            IntWidth::I64 => (a as i64).wrapping_mul(b as i64) as i128,
            IntWidth::I128 => a.wrapping_mul(b),
        }
    }

    fn wrapping_div(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => (a as i32).wrapping_div(b as i32) as i128,
            IntWidth::I64 => (a as i64).wrapping_div(b as i64) as i128,
            IntWidth::I128 => a.wrapping_div(b),
        }
    }

    fn wrapping_rem(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => (a as i32).wrapping_rem(b as i32) as i128,
            IntWidth::I64 => (a as i64).wrapping_rem(b as i64) as i128,
            IntWidth::I128 => a.wrapping_rem(b),
        }
    }

    fn bit_and(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => ((a as i32) & (b as i32)) as i128,
            IntWidth::I64 => ((a as i64) & (b as i64)) as i128,
            IntWidth::I128 => a & b,
        }
    }

    fn bit_or(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => ((a as i32) | (b as i32)) as i128,
            IntWidth::I64 => ((a as i64) | (b as i64)) as i128,
            IntWidth::I128 => a | b,
        }
    }

    fn bit_xor(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => ((a as i32) ^ (b as i32)) as i128,
            IntWidth::I64 => ((a as i64) ^ (b as i64)) as i128,
            IntWidth::I128 => a ^ b,
        }
    }

    fn wrapping_shl(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => (a as i32).wrapping_shl(b as u32) as i128,
            IntWidth::I64 => (a as i64).wrapping_shl(b as u32) as i128,
            IntWidth::I128 => a.wrapping_shl(b as u32),
        }
    }

    fn wrapping_shr(self, a: i128, b: i128) -> i128 {
        match self {
            IntWidth::I32 => (a as i32).wrapping_shr(b as u32) as i128,
            IntWidth::I64 => (a as i64).wrapping_shr(b as u32) as i128,
            IntWidth::I128 => a.wrapping_shr(b as u32),
        }
    }
}

struct Evaluator {
    functions: HashMap<String, ast::Forge>,
    methods: HashMap<(String, String), ast::Forge>,
    globals: HashMap<String, Value>,
    scopes: Vec<HashMap<String, Value>>,
    stdout: String,
    stderr: String,
    steps: usize,
    depth: usize,
    int_width: IntWidth,
    next_handle: i128,
    atomics: HashMap<i128, i128>,
    mutexes: HashMap<i128, i128>,
    channels: HashMap<i128, VecDeque<i128>>,
    threads: HashMap<i128, i128>,
    net_ports: HashMap<i128, i128>,
    net_bufs: HashMap<i128, VecDeque<String>>,
}

impl Evaluator {
    fn new(module: &Module) -> Self {
        let mut eval = Self {
            functions: HashMap::new(),
            methods: HashMap::new(),
            globals: HashMap::new(),
            scopes: vec![HashMap::new()],
            stdout: String::new(),
            stderr: String::new(),
            steps: 0,
            depth: 0,
            int_width: IntWidth::I32,
            next_handle: 1,
            atomics: HashMap::new(),
            mutexes: HashMap::new(),
            channels: HashMap::new(),
            threads: HashMap::new(),
            net_ports: HashMap::new(),
            net_bufs: HashMap::new(),
        };
        eval.register_items(&module.items, None);
        eval
    }

    fn register_items(&mut self, items: &[Item], ward_prefix: Option<&str>) {
        for item in items {
            match item {
                Item::Forge(f) => {
                    if f.body.is_none() {
                        continue;
                    }
                    if let Some(prefix) = ward_prefix {
                        self.functions
                            .insert(format!("{}::{}", prefix, f.name), f.clone());
                    } else {
                        self.functions.insert(f.name.clone(), f.clone());
                    }
                }
                Item::Ward(w) => {
                    let next_prefix = match ward_prefix {
                        Some(p) => format!("{}::{}", p, w.name),
                        None => w.name.clone(),
                    };
                    self.register_items(&w.items, Some(&next_prefix));
                }
                Item::Impl(imp) => {
                    let target_name = type_name(&imp.target);
                    for sub in &imp.items {
                        if let Item::Forge(f) = sub {
                            self.methods
                                .insert((target_name.clone(), f.name.clone()), f.clone());
                            self.functions
                                .insert(format!("{}::{}", target_name, f.name), f.clone());
                        }
                    }
                }
                Item::Static(st) => {
                    if let Some(expr) = &st.value {
                        if let Ok(ControlFlow::Value(v)) = self.eval_expr(expr) {
                            self.globals.insert(st.name.clone(), v);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn tick(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(format!(
                "execution exceeded step limit ({MAX_STEPS} steps); possible infinite loop"
            ));
        }
        Ok(())
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn define_var(&mut self, name: String, value: Value) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, value);
        }
    }

    fn lookup_var(&self, name: &str) -> Option<Value> {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.get(name) {
                return Some(v.clone());
            }
        }
        self.globals.get(name).cloned()
    }

    fn assign_var(&mut self, name: &str, value: Value) -> Result<(), String> {
        for scope in self.scopes.iter_mut().rev() {
            if scope.contains_key(name) {
                scope.insert(name.to_string(), value);
                return Ok(());
            }
        }
        if self.globals.contains_key(name) {
            self.globals.insert(name.to_string(), value);
            return Ok(());
        }
        Err(format!("cannot assign to undefined variable `{name}`"))
    }

    fn run_main(&mut self) -> Result<i64, String> {
        let main_fn = self
            .functions
            .get("main")
            .cloned()
            .ok_or_else(|| "no `forge main()` entrypoint found".to_string())?;
        let val = self.invoke_forge(&main_fn, Vec::new(), None)?;
        match val {
            Value::Int(code) => Ok(code as i64),
            _ => Ok(0),
        }
    }

    fn invoke_forge(
        &mut self,
        forge: &ast::Forge,
        args: Vec<Value>,
        ward_context: Option<&str>,
    ) -> Result<Value, String> {
        if self.depth >= MAX_CALL_DEPTH {
            return Err(format!(
                "maximum call depth ({MAX_CALL_DEPTH}) exceeded in `{}`",
                forge.name
            ));
        }
        self.depth += 1;

        let saved_scopes = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
        let saved_int_width = self.int_width;
        self.int_width = IntWidth::for_forge(forge);
        if let Some(ward) = ward_context {
            self.define_var("__ward__".to_string(), Value::Str(ward.to_string()));
        }

        for (idx, param) in forge.params.iter().enumerate() {
            let val = if idx < args.len() {
                args[idx].clone()
            } else if let Some(default_expr) = &param.default_value {
                match self.eval_expr(default_expr)? {
                    ControlFlow::Value(v) | ControlFlow::Return(v) => v,
                    ControlFlow::Break | ControlFlow::Next => Value::Nil,
                }
            } else {
                Value::Nil
            };
            self.define_var(param.name.clone(), val);
        }

        let result = match &forge.body {
            Some(body) => match self.eval_block(body)? {
                ControlFlow::Value(v) | ControlFlow::Return(v) => Ok(v),
                ControlFlow::Break | ControlFlow::Next => Ok(Value::Nil),
            },
            None => Ok(Value::Nil),
        };

        self.scopes = saved_scopes;
        self.int_width = saved_int_width;
        self.depth -= 1;
        result
    }

    fn eval_block(&mut self, block: &Block) -> Result<ControlFlow, String> {
        self.push_scope();
        let mut last = Value::Nil;
        for stmt in &block.stmts {
            match self.eval_stmt(stmt)? {
                ControlFlow::Value(v) => last = v,
                cf @ (ControlFlow::Return(_) | ControlFlow::Break | ControlFlow::Next) => {
                    self.pop_scope();
                    return Ok(cf);
                }
            }
        }
        if let Some(expr) = &block.expr {
            match self.eval_expr(expr)? {
                ControlFlow::Value(v) => last = v,
                cf @ (ControlFlow::Return(_) | ControlFlow::Break | ControlFlow::Next) => {
                    self.pop_scope();
                    return Ok(cf);
                }
            }
        }
        self.pop_scope();
        Ok(ControlFlow::Value(last))
    }

    fn eval_stmt(&mut self, stmt: &Stmt) -> Result<ControlFlow, String> {
        self.tick()?;
        match stmt {
            Stmt::Expr(expr) => self.eval_expr(expr),
            Stmt::Let { pat, init, .. } => {
                let val = if let Some(expr) = init {
                    match self.eval_expr(expr)? {
                        ControlFlow::Value(v) => v,
                        cf => return Ok(cf),
                    }
                } else {
                    Value::Nil
                };
                self.bind_pattern(pat, val);
                Ok(ControlFlow::Value(Value::Nil))
            }
            Stmt::Assign { target, expr, .. } => {
                let val = match self.eval_expr(expr)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                self.assign_target(target, val)?;
                Ok(ControlFlow::Value(Value::Nil))
            }
        }
    }

    fn bind_pattern(&mut self, pat: &Pattern, val: Value) {
        match pat {
            Pattern::Ident(name, _, _) => {
                self.define_var(name.clone(), val);
            }
            Pattern::Struct { fields, .. } => {
                if let Value::Struct {
                    fields: mut val_fields,
                    ..
                } = val
                {
                    for (fname, subpat) in fields {
                        let fval = val_fields.remove(fname).unwrap_or(Value::Nil);
                        self.bind_pattern(subpat, fval);
                    }
                }
            }
            Pattern::Wildcard => {}
            _ => {}
        }
    }

    fn writeback_resolved_target(
        &mut self,
        root_name: &str,
        resolved: &[(Option<&str>, Option<i128>)],
        val: Value,
    ) -> Result<(), String> {
        if resolved.is_empty() {
            return self.assign_var(root_name, val);
        }
        let mut root_val = self
            .lookup_var(root_name)
            .ok_or_else(|| format!("cannot assign to undefined variable `{root_name}`"))?;
        let mut cursor = &mut root_val;
        let last_idx = resolved.len() - 1;
        for (i, &(field_opt, idx_opt)) in resolved.iter().enumerate() {
            if let Some(field) = field_opt {
                let Value::Struct { fields, .. } = cursor else {
                    return Err("unsupported member assignment target".to_string());
                };
                if !fields.contains_key(field) {
                    return Err(format!("unknown struct field `{field}`"));
                }
                if i == last_idx {
                    fields.insert(field.to_string(), val);
                    break;
                }
                cursor = fields.get_mut(field).expect("field checked above");
            } else if let Some(raw_idx) = idx_opt {
                let Value::Vec(items) = cursor else {
                    return Err("unsupported index assignment target".to_string());
                };
                let idx = usize::try_from(raw_idx).ok().filter(|&k| k < items.len());
                let Some(idx) = idx else {
                    return Err(format!(
                        "index {raw_idx} out of bounds for Vec of length {}",
                        items.len()
                    ));
                };
                if i == last_idx {
                    items[idx] = val;
                    break;
                }
                cursor = &mut items[idx];
            }
        }
        self.assign_var(root_name, root_val)
    }

    fn eval_receiver_with_writeback<'a>(
        &mut self,
        receiver_expr: &'a Expr,
    ) -> Result<(ControlFlow, Option<(&'a str, Vec<(Option<&'a str>, Option<i128>)>)>), String> {
        enum Step<'a> {
            Field(&'a str),
            Index(&'a Expr),
        }
        let mut steps = Vec::new();
        let mut cur = receiver_expr;
        let root_name_opt = loop {
            match cur {
                Expr::Ident(name, _) => break Some(name.as_str()),
                Expr::Member(obj, field, _) => {
                    steps.push(Step::Field(field.as_str()));
                    cur = obj;
                }
                Expr::Index(base, idx_expr) => {
                    steps.push(Step::Index(idx_expr));
                    cur = base;
                }
                _ => break None,
            }
        };
        let Some(root_name) = root_name_opt else {
            return Ok((self.eval_expr(receiver_expr)?, None));
        };
        let Some(mut cur_val) = self.lookup_var(root_name) else {
            return Ok((self.eval_expr(receiver_expr)?, None));
        };
        steps.reverse();
        let mut resolved = Vec::with_capacity(steps.len());
        for step in steps {
            match step {
                Step::Field(field) => {
                    let next_val = match cur_val {
                        Value::Struct { mut fields, .. } => fields
                            .remove(field)
                            .ok_or_else(|| format!("unknown struct field `{field}`"))?,
                        _ => return Err(format!("cannot access field `{field}` on non-struct")),
                    };
                    resolved.push((Some(field), None));
                    cur_val = next_val;
                }
                Step::Index(idx_expr) => {
                    let raw_idx = match self.eval_expr(idx_expr)? {
                        ControlFlow::Value(v) => v.as_int()?,
                        cf => return Ok((cf, None)),
                    };
                    let next_val = match cur_val {
                        Value::Vec(items) => {
                            let idx = usize::try_from(raw_idx)
                                .ok()
                                .filter(|&k| k < items.len())
                                .ok_or_else(|| {
                                    format!(
                                        "index {raw_idx} out of bounds for Vec of length {}",
                                        items.len()
                                    )
                                })?;
                            items[idx].clone()
                        }
                        Value::Bytes(bytes) => {
                            let idx = usize::try_from(raw_idx)
                                .ok()
                                .filter(|&k| k < bytes.len())
                                .ok_or_else(|| {
                                    format!(
                                        "index {raw_idx} out of bounds for Bytes of length {}",
                                        bytes.len()
                                    )
                                })?;
                            Value::Int(i128::from(bytes[idx]))
                        }
                        _ => return Err("cannot index non-Vec value".to_string()),
                    };
                    resolved.push((None, Some(raw_idx)));
                    cur_val = next_val;
                }
            }
        }
        Ok((ControlFlow::Value(cur_val), Some((root_name, resolved))))
    }

    fn assign_target(&mut self, target: &Expr, val: Value) -> Result<(), String> {
        enum AssignStep<'a> {
            Field(&'a str),
            Index(&'a Expr),
        }
        if let Expr::Ident(name, _) = target {
            return self.assign_var(name, val);
        }
        let mut steps = Vec::new();
        let mut cur = target;
        let root_name = loop {
            match cur {
                Expr::Ident(name, _) => break name.as_str(),
                Expr::Member(obj, field, _) => {
                    steps.push(AssignStep::Field(field.as_str()));
                    cur = obj;
                }
                Expr::Index(base, idx_expr) => {
                    steps.push(AssignStep::Index(idx_expr));
                    cur = base;
                }
                _ => return Err("unsupported assignment target".to_string()),
            }
        };
        steps.reverse();
        let mut resolved = Vec::with_capacity(steps.len());
        for step in steps {
            match step {
                AssignStep::Field(f) => resolved.push((Some(f), None)),
                AssignStep::Index(idx_expr) => {
                    let raw_idx = match self.eval_expr(idx_expr)? {
                        ControlFlow::Value(v) => v.as_int()?,
                        _ => return Err("invalid index expression".to_string()),
                    };
                    resolved.push((None, Some(raw_idx)));
                }
            }
        }
        self.writeback_resolved_target(root_name, &resolved, val)
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<ControlFlow, String> {
        self.tick()?;
        match expr {
            Expr::Literal(lit) => {
                let v = match eval_literal(lit) {
                    Value::Int(n) => Value::Int(self.int_width.wrap(n)),
                    other => other,
                };
                Ok(ControlFlow::Value(v))
            }
            Expr::Ident(name, _) => {
                if let Some(val) = self.lookup_var(name) {
                    Ok(ControlFlow::Value(val))
                } else {
                    Err(format!("undefined identifier `{name}`"))
                }
            }
            Expr::Unary(op, inner) => {
                let val = match self.eval_expr(inner)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                let res = match op {
                    UnaryOp::Neg => match val {
                        Value::Int(n) => Value::Int(self.int_width.wrapping_neg(n)),
                        Value::Float(f) => {
                            let res = -f;
                            if !res.is_finite() {
                                return Err("runtime error: non-finite float negation".to_string());
                            }
                            Value::Float(res)
                        }
                        _ => return Err("cannot negate non-numeric value".to_string()),
                    },
                    UnaryOp::Not => Value::Bool(!val.as_bool()?),
                    UnaryOp::BitNot => Value::Int(self.int_width.bit_not(val.as_int()?)),
                    UnaryOp::Deref | UnaryOp::Ref(_) => val,
                };
                Ok(ControlFlow::Value(res))
            }
            Expr::Binary(op, lhs, rhs) => self.eval_binary(op, lhs, rhs),
            Expr::Block(block) => self.eval_block(block),
            Expr::Zone { body, .. } => self.eval_block(body),
            Expr::Given {
                cond,
                then_block,
                else_expr,
            } => {
                let c = match self.eval_expr(cond)? {
                    ControlFlow::Value(v) => v.as_bool()?,
                    cf => return Ok(cf),
                };
                if c {
                    self.eval_block(then_block)
                } else if let Some(el) = else_expr {
                    self.eval_expr(el)
                } else {
                    Ok(ControlFlow::Value(Value::Nil))
                }
            }
            Expr::While { cond, body } => {
                loop {
                    self.tick()?;
                    let c = match self.eval_expr(cond)? {
                        ControlFlow::Value(v) => v.as_bool()?,
                        cf => return Ok(cf),
                    };
                    if !c {
                        break;
                    }
                    match self.eval_block(body)? {
                        ControlFlow::Value(_) | ControlFlow::Next => {}
                        ControlFlow::Break => break,
                        cf @ ControlFlow::Return(_) => return Ok(cf),
                    }
                }
                Ok(ControlFlow::Value(Value::Nil))
            }
            Expr::Loop(body) => {
                loop {
                    self.tick()?;
                    match self.eval_block(body)? {
                        ControlFlow::Value(_) | ControlFlow::Next => {}
                        ControlFlow::Break => break,
                        cf @ ControlFlow::Return(_) => return Ok(cf),
                    }
                }
                Ok(ControlFlow::Value(Value::Nil))
            }
            Expr::Each { var, iter, body } => {
                let iter_val = match self.eval_expr(iter)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                let items = match iter_val {
                    Value::Vec(v) => v,
                    _ => return Err("`each` loop expects a Vec iterable".to_string()),
                };
                for item in items {
                    self.tick()?;
                    self.push_scope();
                    self.define_var(var.clone(), item);
                    let cf = self.eval_block(body)?;
                    self.pop_scope();
                    match cf {
                        ControlFlow::Value(_) | ControlFlow::Next => {}
                        ControlFlow::Break => break,
                        cf @ ControlFlow::Return(_) => return Ok(cf),
                    }
                }
                Ok(ControlFlow::Value(Value::Nil))
            }
            Expr::Branch { target, arms } => {
                let tval = match self.eval_expr(target)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                for arm in arms {
                    self.push_scope();
                    if self.match_pattern(&arm.pattern, &tval) {
                        let guard_ok = if let Some(guard) = &arm.guard {
                            match self.eval_expr(guard)? {
                                ControlFlow::Value(v) => v.as_bool()?,
                                cf => {
                                    self.pop_scope();
                                    return Ok(cf);
                                }
                            }
                        } else {
                            true
                        };
                        if guard_ok {
                            let res = self.eval_expr(&arm.body)?;
                            self.pop_scope();
                            return Ok(res);
                        }
                    }
                    self.pop_scope();
                }
                Ok(ControlFlow::Value(Value::Nil))
            }
            Expr::Return(inner) => {
                let val = match self.eval_expr(inner)? {
                    ControlFlow::Value(v) | ControlFlow::Return(v) => v,
                    cf => return Ok(cf),
                };
                Ok(ControlFlow::Return(val))
            }
            Expr::Break => Ok(ControlFlow::Break),
            Expr::Next => Ok(ControlFlow::Next),
            Expr::WitnessNew(_) => Ok(ControlFlow::Value(Value::Witness)),
            Expr::Array(elems) => {
                let mut vals = Vec::with_capacity(elems.len());
                for elem in elems {
                    match self.eval_expr(elem)? {
                        ControlFlow::Value(v) => vals.push(v),
                        cf => return Ok(cf),
                    }
                }
                Ok(ControlFlow::Value(Value::Vec(vals)))
            }
            Expr::ArrayRepeat(val_expr, count_expr) => {
                let val = match self.eval_expr(val_expr)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                let count = match self.eval_expr(count_expr)? {
                    ControlFlow::Value(v) => v.as_int()?,
                    cf => return Ok(cf),
                };
                let len = usize::try_from(count)
                    .ok()
                    .filter(|&n| n <= 256)
                    .ok_or_else(|| format!("invalid array repeat count: {count}"))?;
                Ok(ControlFlow::Value(Value::Vec(vec![val; len])))
            }
            Expr::StructLiteral { path, fields } => {
                let name = type_name(path);
                let mut evaluated = HashMap::new();
                for (fname, fexpr) in fields {
                    let val = match self.eval_expr(fexpr)? {
                        ControlFlow::Value(v) => v,
                        cf => return Ok(cf),
                    };
                    evaluated.insert(fname.clone(), val);
                }
                Ok(ControlFlow::Value(Value::Struct {
                    name,
                    fields: evaluated,
                }))
            }
            Expr::Member(obj, field, _) => {
                let target = match self.eval_expr(obj)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                match target {
                    Value::Struct { fields, name } => fields
                        .get(field)
                        .cloned()
                        .map(ControlFlow::Value)
                        .ok_or_else(|| format!("shape `{name}` has no field `{field}`")),
                    _ => Err(format!(
                        "cannot access field `{field}` on {}",
                        target.display_text()
                    )),
                }
            }
            Expr::Index(base, idx_expr) => {
                let target = match self.eval_expr(base)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                let raw_idx = match self.eval_expr(idx_expr)? {
                    ControlFlow::Value(v) => v.as_int()?,
                    cf => return Ok(cf),
                };
                match target {
                    Value::Vec(items) => usize::try_from(raw_idx)
                        .ok()
                        .and_then(|idx| items.get(idx))
                        .cloned()
                        .map(ControlFlow::Value)
                        .ok_or_else(|| {
                            format!(
                                "index {raw_idx} out of bounds for Vec of length {}",
                                items.len()
                            )
                        }),
                    Value::Bytes(bytes) => usize::try_from(raw_idx)
                        .ok()
                        .and_then(|idx| bytes.get(idx))
                        .map(|&b| ControlFlow::Value(Value::Int(b as i128)))
                        .ok_or_else(|| {
                            format!(
                                "index {raw_idx} out of bounds for bytes of length {}",
                                bytes.len()
                            )
                        }),
                    _ => Err("indexing is only supported on Vec or bytes values".to_string()),
                }
            }
            Expr::Call(callee, args) => self.eval_call(callee, args),
            Expr::Path(segments, _) => {
                let joined = segments.join("::");
                if let Some(v) = self.lookup_var(&joined) {
                    Ok(ControlFlow::Value(v))
                } else {
                    Ok(ControlFlow::Value(Value::Str(joined)))
                }
            }
            Expr::Cascade { expr, .. } | Expr::Tide(expr) | Expr::Raw(expr) => self.eval_expr(expr),
            Expr::Cast(expr, ty) => {
                let cf = self.eval_expr(expr)?;
                match cf {
                    ControlFlow::Value(v) => {
                        let coerce_int = |n: i128, target: &str| -> Value {
                            match target {
                                "i8" => Value::Int((n as i8) as i128),
                                "i16" => Value::Int((n as i16) as i128),
                                "i32" | "int" => Value::Int((n as i32) as i128),
                                "i64" | "isize" => Value::Int((n as i64) as i128),
                                "u8" => Value::Int((n as u8) as i128),
                                "u16" => Value::Int((n as u16) as i128),
                                "u32" => Value::Int((n as u32) as i128),
                                "u64" | "usize" => Value::Int((n as u64) as i128),
                                "u128" => Value::Int((n as u128) as i128),
                                _ => Value::Int(n),
                            }
                        };
                        let is_int_name = |name: &str| {
                            matches!(
                                name,
                                "int"
                                    | "isize"
                                    | "usize"
                                    | "i8"
                                    | "i16"
                                    | "i32"
                                    | "i64"
                                    | "i128"
                                    | "u8"
                                    | "u16"
                                    | "u32"
                                    | "u64"
                                    | "u128"
                            )
                        };
                        let target_name = match ty {
                            Type::Prim(name) => Some(name.as_str()),
                            Type::Path(segs, _) if segs.len() == 1 => Some(segs[0].as_str()),
                            _ => None,
                        };
                        let coerced = match (target_name, &v) {
                            (Some(name), Value::Int(n)) if is_int_name(name) => {
                                coerce_int(*n, name)
                            }
                            (Some(name), Value::Float(f)) if is_int_name(name) => match name {
                                "i8" => Value::Int((*f as i8) as i128),
                                "i16" => Value::Int((*f as i16) as i128),
                                "i32" | "int" => Value::Int((*f as i32) as i128),
                                "i64" | "isize" => Value::Int((*f as i64) as i128),
                                "i128" => Value::Int(*f as i128),
                                "u8" => Value::Int((*f as u8) as i128),
                                "u16" => Value::Int((*f as u16) as i128),
                                "u32" => Value::Int((*f as u32) as i128),
                                "u64" | "usize" => Value::Int((*f as u64) as i128),
                                "u128" => Value::Int((*f as u128) as i128),
                                _ => Value::Int(*f as i128),
                            },
                            (Some(name), Value::Bool(b)) if is_int_name(name) => {
                                coerce_int(if *b { 1 } else { 0 }, name)
                            }
                            (Some(name), Value::Int(n))
                                if matches!(name, "float" | "f32" | "f64") =>
                            {
                                if name == "f32" {
                                    Value::Float((*n as f32) as f64)
                                } else {
                                    Value::Float(*n as f64)
                                }
                            }
                            (Some(name), Value::Float(f))
                                if matches!(name, "float" | "f32" | "f64") =>
                            {
                                if name == "f32" {
                                    Value::Float((*f as f32) as f64)
                                } else {
                                    Value::Float(*f)
                                }
                            }
                            (Some("bool"), Value::Bool(b)) => Value::Bool(*b),
                            (Some("str"), Value::Str(_)) => v,
                            (Some(name), _) => {
                                return Err(format!("Cannot cast value to '{}'", name));
                            }
                            (None, _) => {
                                return Err(
                                    "Cannot cast value to unsupported target type".to_string()
                                );
                            }
                        };
                        Ok(ControlFlow::Value(coerced))
                    }
                    other => Ok(other),
                }
            }
            Expr::Seek {
                body,
                catch_var,
                catch_body,
            } => match self.eval_block(body) {
                Ok(cf) => Ok(cf),
                Err(err_msg) => {
                    if let Some(cb) = catch_body {
                        self.push_scope();
                        if let Some(var) = catch_var {
                            self.define_var(var.clone(), Value::Str(err_msg));
                        }
                        let res = self.eval_block(cb);
                        self.pop_scope();
                        res
                    } else {
                        Err(err_msg)
                    }
                }
            },
            Expr::Bind { .. } => Ok(ControlFlow::Value(Value::Nil)),
        }
    }

    fn match_pattern(&mut self, pat: &Pattern, val: &Value) -> bool {
        match pat {
            Pattern::Wildcard => true,
            Pattern::Ident(name, _, _) => {
                self.define_var(name.clone(), val.clone());
                true
            }
            Pattern::Literal(lit) => eval_literal(lit) == *val,
            Pattern::Or(pats) => pats.iter().any(|p| self.match_pattern(p, val)),
            _ => false,
        }
    }

    fn eval_binary(
        &mut self,
        op: &BinaryOp,
        lhs: &Expr,
        rhs: &Expr,
    ) -> Result<ControlFlow, String> {
        if matches!(op, BinaryOp::And) {
            let l = match self.eval_expr(lhs)? {
                ControlFlow::Value(v) => v.as_bool()?,
                cf => return Ok(cf),
            };
            if !l {
                return Ok(ControlFlow::Value(Value::Bool(false)));
            }
            let r = match self.eval_expr(rhs)? {
                ControlFlow::Value(v) => v.as_bool()?,
                cf => return Ok(cf),
            };
            return Ok(ControlFlow::Value(Value::Bool(r)));
        }
        if matches!(op, BinaryOp::Or) {
            let l = match self.eval_expr(lhs)? {
                ControlFlow::Value(v) => v.as_bool()?,
                cf => return Ok(cf),
            };
            if l {
                return Ok(ControlFlow::Value(Value::Bool(true)));
            }
            let r = match self.eval_expr(rhs)? {
                ControlFlow::Value(v) => v.as_bool()?,
                cf => return Ok(cf),
            };
            return Ok(ControlFlow::Value(Value::Bool(r)));
        }

        if matches!(op, BinaryOp::Pipeline) {
            return self.eval_pipeline(lhs, rhs);
        }
        let lv = match self.eval_expr(lhs)? {
            ControlFlow::Value(v) => v,
            cf => return Ok(cf),
        };
        let rv = match self.eval_expr(rhs)? {
            ControlFlow::Value(v) => v,
            cf => return Ok(cf),
        };

        let result = match op {
            BinaryOp::Add => match (lv, rv) {
                (Value::Int(a), Value::Int(b)) => Value::Int(self.int_width.wrapping_add(a, b)),
                (Value::Float(a), Value::Float(b)) => {
                    let res = a + b;
                    if !res.is_finite() {
                        return Err("runtime error: non-finite float addition".to_string());
                    }
                    Value::Float(res)
                }
                (Value::Str(a), Value::Str(b)) => Value::Str(format!("{a}{b}")),
                (Value::Bytes(mut a), Value::Bytes(b)) => {
                    a.extend_from_slice(&b);
                    Value::Bytes(a)
                }
                (a, b) => {
                    return Err(format!(
                        "cannot add {} and {}",
                        a.display_text(),
                        b.display_text()
                    ))
                }
            },
            BinaryOp::Sub => match (lv, rv) {
                (Value::Int(a), Value::Int(b)) => Value::Int(self.int_width.wrapping_sub(a, b)),
                (Value::Float(a), Value::Float(b)) => {
                    let res = a - b;
                    if !res.is_finite() {
                        return Err("runtime error: non-finite float subtraction".to_string());
                    }
                    Value::Float(res)
                }
                _ => return Err("cannot subtract non-numeric values".to_string()),
            },
            BinaryOp::Mul => match (lv, rv) {
                (Value::Int(a), Value::Int(b)) => Value::Int(self.int_width.wrapping_mul(a, b)),
                (Value::Float(a), Value::Float(b)) => {
                    let res = a * b;
                    if !res.is_finite() {
                        return Err("runtime error: non-finite float multiplication".to_string());
                    }
                    Value::Float(res)
                }
                _ => return Err("cannot multiply non-numeric values".to_string()),
            },
            BinaryOp::Div => match (lv, rv) {
                (Value::Int(_), Value::Int(0)) => {
                    return Err("runtime error: division by zero".to_string())
                }
                (Value::Int(a), Value::Int(b)) => Value::Int(self.int_width.wrapping_div(a, b)),
                (Value::Float(_), Value::Float(b)) if b == 0.0 => {
                    return Err("runtime error: division by zero".to_string())
                }
                (Value::Float(a), Value::Float(b)) => {
                    let res = a / b;
                    if !res.is_finite() {
                        return Err("runtime error: non-finite float division".to_string());
                    }
                    Value::Float(res)
                }
                _ => return Err("cannot divide non-numeric values".to_string()),
            },
            BinaryOp::Rem => match (lv, rv) {
                (Value::Int(_), Value::Int(0)) => {
                    return Err("runtime error: remainder by zero".to_string())
                }
                (Value::Int(a), Value::Int(b)) => Value::Int(self.int_width.wrapping_rem(a, b)),
                (Value::Float(_), Value::Float(b)) if b == 0.0 => {
                    return Err("runtime error: remainder by zero".to_string())
                }
                (Value::Float(a), Value::Float(b)) => {
                    let res = a % b;
                    if !res.is_finite() {
                        return Err("runtime error: non-finite float remainder".to_string());
                    }
                    Value::Float(res)
                }
                _ => return Err("cannot compute remainder of non-numeric values".to_string()),
            },
            BinaryOp::Eq => Value::Bool(lv == rv),
            BinaryOp::Ne => Value::Bool(lv != rv),
            BinaryOp::Lt => Value::Bool(compare_values(&lv, &rv)? < 0),
            BinaryOp::Le => Value::Bool(compare_values(&lv, &rv)? <= 0),
            BinaryOp::Gt => Value::Bool(compare_values(&lv, &rv)? > 0),
            BinaryOp::Ge => Value::Bool(compare_values(&lv, &rv)? >= 0),
            BinaryOp::BitAnd => Value::Int(self.int_width.bit_and(lv.as_int()?, rv.as_int()?)),
            BinaryOp::BitOr => Value::Int(self.int_width.bit_or(lv.as_int()?, rv.as_int()?)),
            BinaryOp::BitXor => Value::Int(self.int_width.bit_xor(lv.as_int()?, rv.as_int()?)),
            BinaryOp::Shl => Value::Int(self.int_width.wrapping_shl(lv.as_int()?, rv.as_int()?)),
            BinaryOp::Shr => Value::Int(self.int_width.wrapping_shr(lv.as_int()?, rv.as_int()?)),
            BinaryOp::And | BinaryOp::Or | BinaryOp::Pipeline => unreachable!(),
        };
        Ok(ControlFlow::Value(result))
    }

    fn param_is_i64_type(ty: &Type) -> bool {
        matches!(
            ty,
            Type::Prim(ty_name)
                if matches!(ty_name.as_str(), "i64" | "u64" | "isize" | "usize")
        )
    }

    fn eval_expr_with_param_width(
        &mut self,
        expr: &Expr,
        param_is_i64: bool,
    ) -> Result<ControlFlow, String> {
        let prev_width = self.int_width;
        if param_is_i64 && self.int_width == IntWidth::I32 {
            self.int_width = IntWidth::I64;
        }
        let res = self.eval_expr(expr);
        self.int_width = prev_width;
        res
    }

    fn eval_pipeline(&mut self, lhs: &Expr, rhs: &Expr) -> Result<ControlFlow, String> {
        let resolve_fn = |this: &Self, name: &str| {
            this.functions.get(name).cloned().or_else(|| {
                if let Some(Value::Str(ward)) = this.lookup_var("__ward__") {
                    this.functions.get(&format!("{ward}::{name}")).cloned()
                } else {
                    None
                }
            })
        };

        if let Expr::Call(callee, args) = rhs {
            if let Expr::Member(receiver_expr, method_name, _) = callee.as_ref() {
                let suffix = format!("::{method_name}");
                let mut matching_methods = self
                    .functions
                    .iter()
                    .filter(|(k, _)| k.ends_with(&suffix))
                    .map(|(_, f)| f);
                let unambiguous_method = match (matching_methods.next(), matching_methods.next()) {
                    (Some(f), None) => Some(f.clone()),
                    _ => None,
                };
                let lhs_is_i64 = unambiguous_method
                    .as_ref()
                    .and_then(|f| f.params.get(1))
                    .is_some_and(|p| Self::param_is_i64_type(&p.ty));
                let lv = match self.eval_expr_with_param_width(lhs, lhs_is_i64)? {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                let (rcf, writeback) = self.eval_receiver_with_writeback(receiver_expr)?;
                let receiver_val = match rcf {
                    ControlFlow::Value(v) => v,
                    cf => return Ok(cf),
                };
                let resolved_method =
                    self.resolve_method_for_receiver_val(&receiver_val, method_name);
                let mut eval_args = Vec::with_capacity(args.len() + 1);
                eval_args.push(lv);
                for (idx, arg) in args.iter().enumerate() {
                    let pi_i64 = resolved_method
                        .as_ref()
                        .and_then(|f| f.params.get(idx + 2))
                        .is_some_and(|p| Self::param_is_i64_type(&p.ty));
                    match self.eval_expr_with_param_width(&arg.value, pi_i64)? {
                        ControlFlow::Value(v) => eval_args.push(v),
                        cf => return Ok(cf),
                    }
                }
                return self
                    .eval_method_call_with_receiver(
                        writeback.as_ref().map(|(r, s)| (*r, s.as_slice())),
                        receiver_val,
                        method_name,
                        eval_args,
                    )
                    .map(ControlFlow::Value);
            }
        }

        let (callee_name, extra_args): (String, &[ast::Arg]) = match rhs {
            Expr::Ident(name, _) => (name.clone(), &[]),
            Expr::Path(segments, _) => (segments.join("::"), &[]),
            Expr::Call(callee, args) => {
                let name = match callee.as_ref() {
                    Expr::Ident(n, _) => n.clone(),
                    Expr::Path(segs, _) => segs.join("::"),
                    _ => return Err("unsupported pipeline target".to_string()),
                };
                (name, args.as_slice())
            }
            _ => return Err("unsupported pipeline target".to_string()),
        };

        let resolved_target = resolve_fn(self, &callee_name);
        let p0_i64 = resolved_target
            .as_ref()
            .and_then(|f| f.params.first())
            .is_some_and(|p| Self::param_is_i64_type(&p.ty));
        let lv = match self.eval_expr_with_param_width(lhs, p0_i64)? {
            ControlFlow::Value(v) => v,
            cf => return Ok(cf),
        };
        let mut vals = Vec::with_capacity(extra_args.len() + 1);
        vals.push(lv);
        for (idx, arg) in extra_args.iter().enumerate() {
            let pi_i64 = resolved_target
                .as_ref()
                .and_then(|f| f.params.get(idx + 1))
                .is_some_and(|p| Self::param_is_i64_type(&p.ty));
            match self.eval_expr_with_param_width(&arg.value, pi_i64)? {
                ControlFlow::Value(v) => vals.push(v),
                cf => return Ok(cf),
            }
        }

        self.invoke_named_call(&callee_name, vals)
    }

    fn resolve_method_for_receiver_val(
        &self,
        receiver_val: &Value,
        method_name: &str,
    ) -> Option<ast::Forge> {
        if let Value::Struct { name, .. } = receiver_val {
            if let Some(f) = self.functions.get(&format!("{name}::{method_name}")) {
                return Some(f.clone());
            }
        }
        let suffix = format!("::{method_name}");
        let mut matches = self.functions.iter().filter(|(k, _)| k.ends_with(&suffix));
        let first = matches.next().map(|(_, f)| f.clone());
        if matches.next().is_some() {
            None
        } else {
            first
        }
    }

    fn eval_call(&mut self, callee: &Expr, args: &[ast::Arg]) -> Result<ControlFlow, String> {
        // Method call syntax: receiver.method(args...)
        if let Expr::Member(receiver_expr, method_name, _) = callee {
            let (rcf, writeback) = self.eval_receiver_with_writeback(receiver_expr)?;
            let receiver_val = match rcf {
                ControlFlow::Value(v) => v,
                cf => return Ok(cf),
            };
            let resolved_method = self.resolve_method_for_receiver_val(&receiver_val, method_name);
            let mut eval_args = Vec::with_capacity(args.len());
            for (idx, arg) in args.iter().enumerate() {
                let param_is_i64 = resolved_method
                    .as_ref()
                    .and_then(|f| f.params.get(idx + 1))
                    .is_some_and(|p| Self::param_is_i64_type(&p.ty));
                match self.eval_expr_with_param_width(&arg.value, param_is_i64)? {
                    ControlFlow::Value(v) => eval_args.push(v),
                    cf => return Ok(cf),
                }
            }
            return self
                .eval_method_call_with_receiver(
                    writeback.as_ref().map(|(r, s)| (*r, s.as_slice())),
                    receiver_val,
                    method_name,
                    eval_args,
                )
                .map(ControlFlow::Value);
        }

        let callee_name = match callee {
            Expr::Ident(name, _) => name.clone(),
            Expr::Path(segments, _) => segments.join("::"),
            _ => return Err("unsupported call target".to_string()),
        };

        let resolved_target = self.functions.get(&callee_name).cloned().or_else(|| {
            if let Some(Value::Str(ward)) = self.lookup_var("__ward__") {
                self.functions
                    .get(&format!("{ward}::{callee_name}"))
                    .cloned()
            } else {
                None
            }
        });

        let mut eval_args = Vec::with_capacity(args.len());
        for (idx, arg) in args.iter().enumerate() {
            let param_is_i64 = resolved_target
                .as_ref()
                .and_then(|f| f.params.get(idx))
                .is_some_and(|p| Self::param_is_i64_type(&p.ty));
            match self.eval_expr_with_param_width(&arg.value, param_is_i64)? {
                ControlFlow::Value(v) => eval_args.push(v),
                cf => return Ok(cf),
            }
        }

        self.invoke_named_call(&callee_name, eval_args)
    }

    fn invoke_named_call(
        &mut self,
        callee_name: &str,
        eval_args: Vec<Value>,
    ) -> Result<ControlFlow, String> {
        let callee_name = callee_name.to_string();
        // Builtin associated constructors
        if callee_name == "Vec::new" {
            return Ok(ControlFlow::Value(Value::Vec(Vec::new())));
        }
        if callee_name.ends_with("::new") && callee_name.starts_with("Witness") {
            return Ok(ControlFlow::Value(Value::Witness));
        }

        // Direct or ward-qualified forge lookup first (allows user shadowing of builtins)
        if let Some(forge) = self.functions.get(&callee_name).cloned() {
            let ward_ctx = callee_name
                .rsplit_once("::")
                .map(|(prefix, _)| prefix.to_string());
            let res = self.invoke_forge(&forge, eval_args, ward_ctx.as_deref())?;
            return Ok(ControlFlow::Value(res));
        }

        // Unqualified lookup inside current ward
        if let Some(Value::Str(ward)) = self.lookup_var("__ward__") {
            let qualified = format!("{ward}::{callee_name}");
            if let Some(forge) = self.functions.get(&qualified).cloned() {
                let res = self.invoke_forge(&forge, eval_args, Some(&ward))?;
                return Ok(ControlFlow::Value(res));
            }
        }

        // Builtin I/O, intrinsic, and utility functions
        match callee_name.as_str() {
            "println" => {
                if let Some(first) = eval_args.first() {
                    self.stdout.push_str(&first.display_text());
                }
                self.stdout.push('\n');
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "print" => {
                if let Some(first) = eval_args.first() {
                    self.stdout.push_str(&first.display_text());
                }
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "println_int" => {
                if let Some(first) = eval_args.first() {
                    self.stdout.push_str(&first.as_int()?.to_string());
                }
                self.stdout.push('\n');
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "print_int" => {
                if let Some(first) = eval_args.first() {
                    self.stdout.push_str(&first.as_int()?.to_string());
                }
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "eprintln" => {
                if let Some(first) = eval_args.first() {
                    self.stderr.push_str(&first.display_text());
                }
                self.stderr.push('\n');
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "to_str" => {
                let text = eval_args
                    .first()
                    .map(Value::display_text)
                    .unwrap_or_default();
                return Ok(ControlFlow::Value(Value::Str(text)));
            }
            "free_str" => {
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "len" | "path_str_len" | "hash_str_len" | "json_str_len" | "bytes_str_len"
            | "csv_str_len" | "b64_str_len" | "url_str_len" | "semver_str_len" | "uuid_str_len"
            | "toml_str_len" | "glob_str_len" | "dt_str_len" | "ip_str_len" | "re_str_len"
            | "crypto_str_len" | "args_str_len" => {
                let first = eval_args
                    .first()
                    .ok_or_else(|| "len requires 1 argument".to_string())?;
                let n = match first {
                    Value::Str(s) => s.len() as i128,
                    Value::Bytes(b) => b.len() as i128,
                    Value::Vec(v) => v.len() as i128,
                    _ => {
                        return Err(format!(
                            "len expects str, bytes, or Vec, got {}",
                            first.display_text()
                        ))
                    }
                };
                return Ok(ControlFlow::Value(Value::Int(n)));
            }
            "byte_at" | "path_byte_at" | "hash_byte_at" | "json_byte_at" | "bytes_byte_at"
            | "csv_byte_at" | "b64_byte_at" | "url_byte_at" | "semver_byte_at"
            | "uuid_byte_raw" | "toml_byte_at" | "glob_byte_at" | "dt_byte_at" | "ip_byte_at"
            | "re_byte_at" | "crypto_byte_at" | "args_byte_at" => {
                if eval_args.len() < 2 {
                    return Err("byte_at requires 2 arguments".to_string());
                }
                let raw_bytes: &[u8] = match &eval_args[0] {
                    Value::Str(s) => s.as_bytes(),
                    Value::Bytes(b) => b.as_slice(),
                    other => {
                        return Err(format!(
                            "byte_at expects str or bytes as first argument, got {}",
                            other.display_text()
                        ))
                    }
                };
                let idx = eval_args[1].as_int()?;
                let b = if idx < 0 || idx >= raw_bytes.len() as i128 {
                    -1i128
                } else {
                    raw_bytes[idx as usize] as i128
                };
                return Ok(ControlFlow::Value(Value::Int(b)));
            }
            "slice" | "str_slice" | "path_str_slice" => {
                if eval_args.len() < 3 {
                    return Err("slice requires 3 arguments".to_string());
                }
                let s = match &eval_args[0] {
                    Value::Str(s) => s.as_bytes(),
                    other => return Err(format!("slice expects str, got {}", other.display_text())),
                };
                let start = eval_args[1].as_int()?.max(0) as usize;
                let end = eval_args[2].as_int()?.max(0) as usize;
                let lo = start.min(s.len());
                let hi = end.min(s.len());
                let out = if lo >= hi {
                    String::new()
                } else {
                    String::from_utf8_lossy(&s[lo..hi]).into_owned()
                };
                return Ok(ControlFlow::Value(Value::Str(out)));
            }
            "concat" | "str_concat" | "path_str_concat" | "env_str_dup_concat" => {
                if eval_args.len() < 2 {
                    return Err("concat requires 2 arguments".to_string());
                }
                let a = match &eval_args[0] {
                    Value::Str(s) => s.as_str(),
                    other => return Err(format!("concat expects str, got {}", other.display_text())),
                };
                let b = match &eval_args[1] {
                    Value::Str(s) => s.as_str(),
                    other => return Err(format!("concat expects str, got {}", other.display_text())),
                };
                return Ok(ControlFlow::Value(Value::Str(format!("{}{}", a, b))));
            }
            "trim" | "str_trim" => {
                let s = match eval_args.first() {
                    Some(Value::Str(s)) => s.trim().to_string(),
                    _ => return Err("trim expects 1 str argument".to_string()),
                };
                return Ok(ControlFlow::Value(Value::Str(s)));
            }
            "replace" | "str_replace" => {
                if eval_args.len() < 3 {
                    return Err("replace requires 3 arguments".to_string());
                }
                let (s, from, to) = match (&eval_args[0], &eval_args[1], &eval_args[2]) {
                    (Value::Str(s), Value::Str(f), Value::Str(t)) => (s, f, t),
                    _ => return Err("replace expects 3 str arguments".to_string()),
                };
                let out = if from.is_empty() {
                    s.clone()
                } else {
                    s.replace(from.as_str(), to.as_str())
                };
                return Ok(ControlFlow::Value(Value::Str(out)));
            }
            "to_lower" | "str_to_lower" => {
                let s = match eval_args.first() {
                    Some(Value::Str(s)) => s.to_lowercase(),
                    _ => return Err("to_lower expects 1 str argument".to_string()),
                };
                return Ok(ControlFlow::Value(Value::Str(s)));
            }
            "to_upper" | "str_to_upper" => {
                let s = match eval_args.first() {
                    Some(Value::Str(s)) => s.to_uppercase(),
                    _ => return Err("to_upper expects 1 str argument".to_string()),
                };
                return Ok(ControlFlow::Value(Value::Str(s)));
            }
            "str_free" | "path_free_str" => {
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "args_raw_count" => {
                return Ok(ControlFlow::Value(Value::Int(4)));
            }
            "args_raw_get" => {
                let idx = eval_args
                    .first()
                    .ok_or_else(|| "args_raw_get requires 1 argument".to_string())?
                    .as_int()?;
                let demo_args = ["izel-playground", "--mode", "wasm", "demo.iz"];
                let val = usize::try_from(idx)
                    .ok()
                    .and_then(|i| demo_args.get(i).copied())
                    .unwrap_or("");
                return Ok(ControlFlow::Value(Value::Str(val.to_string())));
            }
            "args_raw_free" => {
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "proc_raw_pid" => {
                return Ok(ControlFlow::Value(Value::Int(1000)));
            }
            "proc_raw_run" => {
                let cmd = match eval_args.first() {
                    Some(Value::Str(s)) => s.trim(),
                    _ => "",
                };
                let code = if cmd == "true" || cmd == ":" || cmd.starts_with("echo ") {
                    0
                } else if cmd == "false" {
                    1
                } else {
                    126
                };
                return Ok(ControlFlow::Value(Value::Int(code)));
            }
            "net_raw_tcp_listen" => {
                let addr = match eval_args.first() {
                    Some(Value::Str(s)) => s.trim(),
                    _ => "",
                };
                if addr.is_empty() || !addr.contains(':') {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                let h = self.next_handle;
                self.next_handle += 1;
                let port = addr
                    .rsplit(':')
                    .next()
                    .and_then(|p| p.parse::<i128>().ok())
                    .filter(|p| (1..=65535).contains(p))
                    .unwrap_or(40000 + (h % 20000));
                self.net_ports.insert(h, port);
                self.net_bufs.insert(h, VecDeque::new());
                return Ok(ControlFlow::Value(Value::Int(h)));
            }
            "net_raw_tcp_local_port" | "net_raw_udp_local_port" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let port = self.net_ports.get(&h).copied().unwrap_or(-1);
                return Ok(ControlFlow::Value(Value::Int(port)));
            }
            "net_raw_tcp_accept" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                if !self.net_ports.contains_key(&h) {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                let s = self.next_handle;
                self.next_handle += 1;
                self.net_bufs.insert(s, VecDeque::new());
                return Ok(ControlFlow::Value(Value::Int(s)));
            }
            "net_raw_tcp_connect" => {
                let addr = match eval_args.first() {
                    Some(Value::Str(s)) => s.trim(),
                    _ => "",
                };
                if addr.is_empty() || !addr.contains(':') {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                let s = self.next_handle;
                self.next_handle += 1;
                self.net_bufs.insert(s, VecDeque::new());
                return Ok(ControlFlow::Value(Value::Int(s)));
            }
            "net_raw_tcp_connect_port" => {
                let host = match eval_args.first() {
                    Some(Value::Str(s)) => s.trim(),
                    _ => "",
                };
                let port = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                if host.is_empty() || !(1..=65535).contains(&port) {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                let s = self.next_handle;
                self.next_handle += 1;
                self.net_bufs.insert(s, VecDeque::new());
                return Ok(ControlFlow::Value(Value::Int(s)));
            }
            "net_raw_tcp_write" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let data = match eval_args.get(1) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Ok(ControlFlow::Value(Value::Int(-1))),
                };
                if let Some(q) = self.net_bufs.get_mut(&h) {
                    let len = data.len() as i128;
                    q.push_back(data);
                    return Ok(ControlFlow::Value(Value::Int(len)));
                }
                return Ok(ControlFlow::Value(Value::Int(-1)));
            }
            "net_raw_tcp_read" | "net_raw_udp_recv" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let max_bytes = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                let cap = usize::try_from(max_bytes).unwrap_or(0).min(65536);
                let msg = self
                    .net_bufs
                    .get_mut(&h)
                    .and_then(|q| q.pop_front())
                    .unwrap_or_default();
                let out: String = msg.chars().take(cap).collect();
                return Ok(ControlFlow::Value(Value::Str(out)));
            }
            "net_raw_tcp_close" | "net_raw_udp_close" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let removed_p = self.net_ports.remove(&h).is_some();
                let removed_b = self.net_bufs.remove(&h).is_some();
                let rc = if removed_p || removed_b { 0 } else { -1 };
                return Ok(ControlFlow::Value(Value::Int(rc)));
            }
            "net_raw_udp_bind" => {
                let addr = match eval_args.first() {
                    Some(Value::Str(s)) => s.trim(),
                    _ => "",
                };
                if addr.is_empty() || !addr.contains(':') {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                let h = self.next_handle;
                self.next_handle += 1;
                let port = addr
                    .rsplit(':')
                    .next()
                    .and_then(|p| p.parse::<i128>().ok())
                    .filter(|p| (1..=65535).contains(p))
                    .unwrap_or(50000 + (h % 15000));
                self.net_ports.insert(h, port);
                self.net_bufs.insert(h, VecDeque::new());
                return Ok(ControlFlow::Value(Value::Int(h)));
            }
            "net_raw_udp_send_to" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let addr = match eval_args.get(1) {
                    Some(Value::Str(s)) => s.trim().to_string(),
                    _ => return Ok(ControlFlow::Value(Value::Int(-1))),
                };
                let data = match eval_args.get(2) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Ok(ControlFlow::Value(Value::Int(-1))),
                };
                if !self.net_ports.contains_key(&h) {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                let target_port = addr.rsplit(':').next().and_then(|p| p.parse::<i128>().ok());
                let target_h = target_port.and_then(|tp| {
                    self.net_ports
                        .iter()
                        .find_map(|(&id, &p)| if p == tp { Some(id) } else { None })
                });
                let len = data.len() as i128;
                if let Some(th) = target_h {
                    if let Some(q) = self.net_bufs.get_mut(&th) {
                        q.push_back(data);
                    }
                }
                return Ok(ControlFlow::Value(Value::Int(len)));
            }
            "net_raw_udp_send_to_port" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let port = eval_args
                    .get(2)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let data = match eval_args.get(3) {
                    Some(Value::Str(s)) => s.clone(),
                    _ => return Ok(ControlFlow::Value(Value::Int(-1))),
                };
                if !self.net_ports.contains_key(&h) || !(1..=65535).contains(&port) {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                let target_h =
                    self.net_ports
                        .iter()
                        .find_map(|(&id, &p)| if p == port { Some(id) } else { None });
                let len = data.len() as i128;
                if let Some(th) = target_h {
                    if let Some(q) = self.net_bufs.get_mut(&th) {
                        q.push_back(data);
                    }
                }
                return Ok(ControlFlow::Value(Value::Int(len)));
            }
            "net_raw_free" => {
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "sync_raw_atomic_new" => {
                let init = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                let h = self.next_handle;
                self.next_handle += 1;
                self.atomics.insert(h, init);
                return Ok(ControlFlow::Value(Value::Int(h)));
            }
            "sync_raw_atomic_load" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let v = self.atomics.get(&h).copied().unwrap_or(0);
                return Ok(ControlFlow::Value(Value::Int(v)));
            }
            "sync_raw_atomic_store" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let val = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                if let Some(slot) = self.atomics.get_mut(&h) {
                    *slot = val;
                    return Ok(ControlFlow::Value(Value::Int(0)));
                }
                return Ok(ControlFlow::Value(Value::Int(-1)));
            }
            "sync_raw_atomic_fetch_add" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let delta = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                if let Some(slot) = self.atomics.get_mut(&h) {
                    let prev = *slot;
                    *slot = prev.wrapping_add(delta);
                    return Ok(ControlFlow::Value(Value::Int(prev)));
                }
                return Ok(ControlFlow::Value(Value::Int(0)));
            }
            "sync_raw_atomic_cas" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let expected = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                let desired = eval_args
                    .get(2)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                if let Some(slot) = self.atomics.get_mut(&h) {
                    if *slot == expected {
                        *slot = desired;
                        return Ok(ControlFlow::Value(Value::Int(1)));
                    }
                    return Ok(ControlFlow::Value(Value::Int(0)));
                }
                return Ok(ControlFlow::Value(Value::Int(-1)));
            }
            "sync_raw_atomic_free" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let rc = if self.atomics.remove(&h).is_some() {
                    0
                } else {
                    -1
                };
                return Ok(ControlFlow::Value(Value::Int(rc)));
            }
            "sync_raw_mutex_new" => {
                let init = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                let h = self.next_handle;
                self.next_handle += 1;
                self.mutexes.insert(h, init);
                return Ok(ControlFlow::Value(Value::Int(h)));
            }
            "sync_raw_mutex_get" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let v = self.mutexes.get(&h).copied().unwrap_or(0);
                return Ok(ControlFlow::Value(Value::Int(v)));
            }
            "sync_raw_mutex_set" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let val = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                if let Some(slot) = self.mutexes.get_mut(&h) {
                    *slot = val;
                    return Ok(ControlFlow::Value(Value::Int(0)));
                }
                return Ok(ControlFlow::Value(Value::Int(-1)));
            }
            "sync_raw_mutex_add" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let delta = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                if let Some(slot) = self.mutexes.get_mut(&h) {
                    *slot = slot.wrapping_add(delta);
                    return Ok(ControlFlow::Value(Value::Int(*slot)));
                }
                return Ok(ControlFlow::Value(Value::Int(0)));
            }
            "sync_raw_mutex_free" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let rc = if self.mutexes.remove(&h).is_some() {
                    0
                } else {
                    -1
                };
                return Ok(ControlFlow::Value(Value::Int(rc)));
            }
            "sync_raw_chan_new" => {
                let h = self.next_handle;
                self.next_handle += 1;
                self.channels.insert(h, VecDeque::new());
                return Ok(ControlFlow::Value(Value::Int(h)));
            }
            "sync_raw_chan_send" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let val = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                if let Some(q) = self.channels.get_mut(&h) {
                    q.push_back(val);
                    return Ok(ControlFlow::Value(Value::Int(0)));
                }
                return Ok(ControlFlow::Value(Value::Int(-1)));
            }
            "sync_raw_chan_recv" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let v = self
                    .channels
                    .get_mut(&h)
                    .and_then(|q| q.pop_front())
                    .unwrap_or(0);
                return Ok(ControlFlow::Value(Value::Int(v)));
            }
            "sync_raw_chan_free" => {
                let h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let rc = if self.channels.remove(&h).is_some() {
                    0
                } else {
                    -1
                };
                return Ok(ControlFlow::Value(Value::Int(rc)));
            }
            "thread_raw_available_parallelism" => {
                return Ok(ControlFlow::Value(Value::Int(4)));
            }
            "thread_raw_current_id" => {
                return Ok(ControlFlow::Value(Value::Int(1)));
            }
            "thread_raw_yield" => {
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "thread_raw_sleep_ms" => {
                let ms = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let rc = if ms < 0 { -1 } else { 0 };
                return Ok(ControlFlow::Value(Value::Int(rc)));
            }
            "thread_raw_spawn_add" => {
                let atom_h = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let delta = eval_args
                    .get(1)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(0);
                let iters = eval_args
                    .get(2)
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                if !(0..=1_000_000).contains(&iters) {
                    return Ok(ControlFlow::Value(Value::Int(-1)));
                }
                if let Some(slot) = self.atomics.get_mut(&atom_h) {
                    *slot = slot.wrapping_add(delta.wrapping_mul(iters));
                    let final_val = *slot;
                    let th = self.next_handle;
                    self.next_handle += 1;
                    self.threads.insert(th, final_val);
                    return Ok(ControlFlow::Value(Value::Int(th)));
                }
                return Ok(ControlFlow::Value(Value::Int(-1)));
            }
            "thread_raw_join" => {
                let th = eval_args
                    .first()
                    .map(|v| v.as_int())
                    .transpose()?
                    .unwrap_or(-1);
                let v = self.threads.remove(&th).unwrap_or(0);
                return Ok(ControlFlow::Value(Value::Int(v)));
            }
            "assert" => {
                let cond = eval_args
                    .first()
                    .ok_or_else(|| "assert requires 1 argument".to_string())?
                    .as_bool()?;
                if !cond {
                    return Err("assertion failed".to_string());
                }
                return Ok(ControlFlow::Value(Value::Nil));
            }
            "assert_eq" => {
                if eval_args.len() < 2 {
                    return Err("assert_eq requires 2 arguments".to_string());
                }
                if eval_args[0] != eval_args[1] {
                    return Err(format!(
                        "assertion failed: `{}` != `{}`",
                        eval_args[0].display_text(),
                        eval_args[1].display_text()
                    ));
                }
                return Ok(ControlFlow::Value(Value::Nil));
            }
            _ => {}
        }

        Err(format!("unknown function `{callee_name}`"))
    }

    fn read_resolved_target(
        &self,
        root_name: &str,
        steps: &[(Option<&str>, Option<i128>)],
    ) -> Option<Value> {
        let mut cur = self.lookup_var(root_name)?.clone();
        for &(field_opt, idx_opt) in steps {
            if let Some(field) = field_opt {
                if let Value::Struct { mut fields, .. } = cur {
                    cur = fields.remove(field)?;
                } else {
                    return None;
                }
            } else if let Some(raw_idx) = idx_opt {
                if let Value::Vec(items) = cur {
                    let idx = usize::try_from(raw_idx).ok()?;
                    cur = items.get(idx)?.clone();
                } else {
                    return None;
                }
            }
        }
        Some(cur)
    }

    fn eval_method_call_with_receiver(
        &mut self,
        writeback: Option<(&str, &[(Option<&str>, Option<i128>)])>,
        mut receiver_val: Value,
        method_name: &str,
        args: Vec<Value>,
    ) -> Result<Value, String> {
        if matches!(method_name, "push" | "pop") {
            if let Some((root_name, steps)) = writeback {
                receiver_val = self.read_resolved_target(root_name, steps).ok_or_else(|| {
                    format!(
                        "receiver target `{root_name}` was invalidated during argument evaluation"
                    )
                })?;
            } else if matches!(receiver_val, Value::Vec(_)) {
                return Err(format!(
                    "cannot call mutating method `{method_name}` on temporary Vec"
                ));
            }
        }
        match &mut receiver_val {
            Value::Vec(items) => match method_name {
                "push" => {
                    let item = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| "Vec::push requires 1 argument".to_string())?;
                    items.push(item);
                    if let Some((root_name, steps)) = writeback {
                        self.writeback_resolved_target(root_name, steps, receiver_val)?;
                    }
                    Ok(Value::Nil)
                }
                "pop" => {
                    let popped = items.pop().unwrap_or(Value::Nil);
                    if let Some((root_name, steps)) = writeback {
                        self.writeback_resolved_target(root_name, steps, receiver_val)?;
                    }
                    Ok(popped)
                }
                "len" => Ok(Value::Int(items.len() as i128)),
                "is_empty" => Ok(Value::Bool(items.is_empty())),
                "get" => {
                    let raw_idx = args
                        .first()
                        .ok_or_else(|| "Vec::get requires 1 index argument".to_string())?
                        .as_int()?;
                    Ok(usize::try_from(raw_idx)
                        .ok()
                        .and_then(|idx| items.get(idx))
                        .cloned()
                        .unwrap_or(Value::Nil))
                }
                _ => Err(format!("unknown Vec method `{method_name}`")),
            },
            Value::Str(s) => match method_name {
                "len" => Ok(Value::Int(s.len() as i128)),
                "is_empty" => Ok(Value::Bool(s.is_empty())),
                _ => Err(format!("unknown String method `{method_name}`")),
            },
            Value::Struct { name, .. } => {
                let struct_name = name.clone();
                if let Some(forge) = self
                    .methods
                    .get(&(struct_name.clone(), method_name.to_string()))
                    .cloned()
                {
                    let mut full_args = Vec::with_capacity(args.len() + 1);
                    full_args.push(receiver_val);
                    full_args.extend(args);
                    self.invoke_forge(&forge, full_args, None)
                } else {
                    Err(format!(
                        "unknown method `{method_name}` on shape `{struct_name}`"
                    ))
                }
            }
            _ => Err(format!(
                "cannot call method `{method_name}` on {}",
                receiver_val.display_text()
            )),
        }
    }
}

fn eval_literal(lit: &Literal) -> Value {
    match lit {
        Literal::Int(n) => Value::Int(*n),
        Literal::Float(f) => Value::Float(*f),
        Literal::Str(s) => Value::Str(unescape_str(s)),
        Literal::Bool(b) => Value::Bool(*b),
        Literal::ByteStr(b) => Value::Bytes(b.clone()),
        Literal::Nil => Value::Nil,
    }
}

fn unescape_str(raw: &str) -> String {
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn compare_values(a: &Value, b: &Value) -> Result<i32, String> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(x.cmp(y) as i32),
        (Value::Float(x), Value::Float(y)) => x
            .partial_cmp(y)
            .map(|ord| ord as i32)
            .ok_or_else(|| "cannot compare NaN values".to_string()),
        (Value::Str(x), Value::Str(y)) => Ok(x.cmp(y) as i32),
        (Value::Bytes(x), Value::Bytes(y)) => Ok(x.cmp(y) as i32),
        _ => Err(format!(
            "cannot compare {} and {}",
            a.display_text(),
            b.display_text()
        )),
    }
}

fn type_name(ty: &Type) -> String {
    match ty {
        Type::Prim(s) => s.clone(),
        Type::Path(segments, _) => segments.join("::"),
        _ => "Unknown".to_string(),
    }
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn parse_embedded_module(source: &str, source_id: u32) -> Module {
    let mut lexer = izel_lexer::Lexer::new(source, izel_span::SourceId(source_id));
    let mut tokens = Vec::new();
    loop {
        let token = lexer.next_token();
        let kind = token.kind;
        tokens.push(token);
        if kind == izel_lexer::TokenKind::Eof {
            break;
        }
    }
    let mut parser = izel_parser::Parser::new(tokens, source.to_string());
    let cst = parser.parse_source_file();
    let lowerer = izel_ast_lower::Lowerer::new(source);
    lowerer.lower_module(&cst)
}

fn merge_embedded_stdlib(user_ast: &Module) -> Module {
    let mut need_str = false;
    let mut need_path = false;
    let mut need_hash = false;
    let mut need_json = false;
    let mut need_bytes = false;
    let mut need_csv = false;
    let mut need_base64 = false;
    let mut need_url = false;
    let mut need_semver = false;
    let mut need_uuid = false;
    let mut need_toml = false;
    let mut need_glob = false;
    let mut need_datetime = false;
    let mut need_ip = false;
    let mut need_regex = false;
    let mut need_crypto = false;
    let mut need_args = false;
    let mut need_process = false;
    let mut need_net = false;
    let mut need_sync = false;
    let mut need_thread = false;

    for item in &user_ast.items {
        if let Item::Draw(d) = item {
            let joined = d.path.join("/");
            match joined.as_str() {
                "std/str" => need_str = true,
                "std/path" => need_path = true,
                "std/hash" => need_hash = true,
                "std/json" => need_json = true,
                "std/bytes" => need_bytes = true,
                "std/csv" => need_csv = true,
                "std/base64" => need_base64 = true,
                "std/url" => need_url = true,
                "std/semver" => need_semver = true,
                "std/uuid" => need_uuid = true,
                "std/toml" => need_toml = true,
                "std/glob" => need_glob = true,
                "std/datetime" => need_datetime = true,
                "std/ip" => need_ip = true,
                "std/regex" => need_regex = true,
                "std/crypto" => need_crypto = true,
                "std/args" => need_args = true,
                "std/process" => need_process = true,
                "std/net" => need_net = true,
                "std/sync" => need_sync = true,
                "std/thread" => need_thread = true,
                _ => {}
            }
        }
    }

    if !need_str
        && !need_path
        && !need_hash
        && !need_json
        && !need_bytes
        && !need_csv
        && !need_base64
        && !need_url
        && !need_semver
        && !need_uuid
        && !need_toml
        && !need_glob
        && !need_datetime
        && !need_ip
        && !need_regex
        && !need_crypto
        && !need_args
        && !need_process
        && !need_net
        && !need_sync
        && !need_thread
    {
        return user_ast.clone();
    }

    let mut merged_items = Vec::new();
    let mut next_id = 100u32;
    for (enabled, src) in [
        (need_str, STD_STR_SRC),
        (need_path, STD_PATH_SRC),
        (need_hash, STD_HASH_SRC),
        (need_json, STD_JSON_SRC),
        (need_bytes, STD_BYTES_SRC),
        (need_csv, STD_CSV_SRC),
        (need_base64, STD_BASE64_SRC),
        (need_url, STD_URL_SRC),
        (need_semver, STD_SEMVER_SRC),
        (need_uuid, STD_UUID_SRC),
        (need_toml, STD_TOML_SRC),
        (need_glob, STD_GLOB_SRC),
        (need_datetime, STD_DATETIME_SRC),
        (need_ip, STD_IP_SRC),
        (need_regex, STD_REGEX_SRC),
        (need_crypto, STD_CRYPTO_SRC),
        (need_args, STD_ARGS_SRC),
        (need_process, STD_PROCESS_SRC),
        (need_net, STD_NET_SRC),
        (need_sync, STD_SYNC_SRC),
        (need_thread, STD_THREAD_SRC),
    ] {
        if enabled {
            let m = parse_embedded_module(src, next_id);
            next_id += 1;
            for item in m.items {
                if !matches!(item, Item::Draw(_)) {
                    merged_items.push(item);
                }
            }
        }
    }
    merged_items.extend(user_ast.items.iter().cloned());

    Module {
        items: merged_items,
    }
}

fn compile_frontend(source: &str) -> Result<(usize, Module, Module, Vec<String>), String> {
    if source.trim().is_empty() {
        return Err("error: source is empty".to_string());
    }

    let source_id = izel_span::SourceId(1);
    let mut lexer = izel_lexer::Lexer::new(source, source_id);
    let mut tokens = Vec::new();

    loop {
        let token = lexer.next_token();
        let kind = token.kind;
        tokens.push(token);
        if kind == izel_lexer::TokenKind::Eof {
            break;
        }
    }

    let mut parser = izel_parser::Parser::new(tokens.clone(), source.to_string());
    let cst = parser.parse_source_file();

    let lowerer = izel_ast_lower::Lowerer::new(source);
    let ast = lowerer.lower_module(&cst);

    let combined_ast = merge_embedded_stdlib(&ast);

    let mut typeck = izel_typeck::TypeChecker::with_builtins();
    typeck.check_ast(&combined_ast);

    let diagnostics: Vec<String> = typeck
        .diagnostics
        .iter()
        .map(|d| d.message.clone())
        .collect();

    Ok((tokens.len(), ast, combined_ast, diagnostics))
}

#[wasm_bindgen]
pub fn repl_eval(source: &str) -> String {
    let (token_count, _ast, _combined, diagnostics) = match compile_frontend(source) {
        Ok(res) => res,
        Err(msg) => return msg,
    };

    let mut out = String::new();
    out.push_str(&format!("Tokens: {token_count}\n"));

    if diagnostics.is_empty() {
        out.push_str("Status: typecheck passed\n");
        out.push_str("Result: source accepted by frontend pipeline\n");
    } else {
        out.push_str(&format!(
            "Status: typecheck failed with {} diagnostic(s)\n",
            diagnostics.len()
        ));
        for (idx, msg) in diagnostics.iter().enumerate() {
            out.push_str(&format!("{}. {}\n", idx + 1, msg));
        }
    }

    out
}

#[wasm_bindgen]
pub fn inspect_ast(source: &str) -> String {
    let (token_count, ast, _combined, diagnostics) = match compile_frontend(source) {
        Ok(res) => res,
        Err(msg) => return format!("AST inspection failed:\n{msg}"),
    };

    let mut lines = vec![
        format!("Tokens: {token_count}"),
        format!("Declarations: {}", ast.items.len()),
        format!("Diagnostics: {}", diagnostics.len()),
    ];

    for item in &ast.items {
        match item {
            Item::Forge(f) => {
                let flow_prefix = if f.is_flow { "flow " } else { "" };
                let effects = if f.effects.is_empty() {
                    String::new()
                } else {
                    format!(" [effects: {}]", f.effects.join(", "))
                };
                lines.push(format!(
                    "  - {}forge {}({} param(s)){}",
                    flow_prefix,
                    f.name,
                    f.params.len(),
                    effects
                ));
            }
            Item::Shape(s) => {
                lines.push(format!(
                    "  - shape {} ({} field(s))",
                    s.name,
                    s.fields.len()
                ));
            }
            Item::Scroll(sc) => {
                lines.push(format!(
                    "  - scroll {} ({} variant(s))",
                    sc.name,
                    sc.variants.len()
                ));
            }
            Item::Ward(w) => {
                lines.push(format!("  - ward {} ({} item(s))", w.name, w.items.len()));
            }
            Item::Draw(d) => {
                lines.push(format!("  - draw {}", d.path.join("/")));
            }
            Item::Weave(w) => {
                lines.push(format!(
                    "  - weave {} ({} method(s))",
                    w.name,
                    w.methods.len()
                ));
            }
            Item::Impl(im) => {
                lines.push(format!(
                    "  - impl {} ({} item(s))",
                    type_name(&im.target),
                    im.items.len()
                ));
            }
            Item::Dual(d) => {
                lines.push(format!("  - dual {}", d.name));
            }
            Item::Static(st) => {
                lines.push(format!("  - static {}", st.name));
            }
            Item::Alias(a) => {
                lines.push(format!("  - alias {}", a.name));
            }
            Item::Macro(m) => {
                lines.push(format!("  - macro {}", m.name));
            }
            Item::Echo(_) => {
                lines.push("  - echo".to_string());
            }
            Item::Bridge(b) => {
                lines.push(format!("  - bridge {}", b.abi.as_deref().unwrap_or("C")));
            }
        }
    }

    if !diagnostics.is_empty() {
        lines.push("Diagnostics detail:".to_string());
        for (idx, d) in diagnostics.iter().enumerate() {
            lines.push(format!("  {}. {}", idx + 1, d));
        }
    }

    lines.join("\n")
}

#[wasm_bindgen]
pub fn run_playground(source: &str) -> String {
    let (token_count, _ast, combined_ast, diagnostics) = match compile_frontend(source) {
        Ok(res) => res,
        Err(msg) => {
            return format!(
                "{{\"ok\":false,\"tokens\":0,\"frontend_status\":{},\"diagnostics\":[{}],\"runtime_ok\":false,\"exit_code\":1,\"stdout\":\"\",\"stderr\":\"\"}}",
                json_escape(&msg),
                json_escape(&msg)
            );
        }
    };

    if !diagnostics.is_empty() {
        let diag_json: Vec<String> = diagnostics.iter().map(|d| json_escape(d)).collect();
        let status = format!("typecheck failed with {} diagnostic(s)", diagnostics.len());
        return format!(
            "{{\"ok\":false,\"tokens\":{},\"frontend_status\":{},\"diagnostics\":[{}],\"runtime_ok\":false,\"exit_code\":1,\"stdout\":\"\",\"stderr\":\"\"}}",
            token_count,
            json_escape(&status),
            diag_json.join(",")
        );
    }

    let mut evaluator = Evaluator::new(&combined_ast);
    match evaluator.run_main() {
        Ok(exit_code) => format!(
            "{{\"ok\":true,\"tokens\":{},\"frontend_status\":\"typecheck passed\",\"diagnostics\":[],\"runtime_ok\":true,\"exit_code\":{},\"stdout\":{},\"stderr\":{}}}",
            token_count,
            exit_code,
            json_escape(&evaluator.stdout),
            json_escape(&evaluator.stderr)
        ),
        Err(runtime_err) => {
            let mut stderr = evaluator.stderr;
            if !stderr.is_empty() && !stderr.ends_with('\n') {
                stderr.push('\n');
            }
            stderr.push_str(&runtime_err);
            format!(
                "{{\"ok\":false,\"tokens\":{},\"frontend_status\":\"typecheck passed\",\"diagnostics\":[],\"runtime_ok\":false,\"exit_code\":1,\"stdout\":{},\"stderr\":{}}}",
                token_count,
                json_escape(&evaluator.stdout),
                json_escape(&stderr)
            )
        }
    }
}

#[wasm_bindgen]
pub fn format_izel(source: &str) -> String {
    izel_fmt::format_source(source)
}

#[wasm_bindgen]
pub fn lint_izel(source: &str) -> String {
    let (_tokens, ast, _combined, _diags) = match compile_frontend(source) {
        Ok(res) => res,
        Err(msg) => return format!("Lint failed:\n{msg}"),
    };
    let diags = izel_lint::default_lint_manager().run(&ast);
    if diags.is_empty() {
        return "No lint warnings.".to_string();
    }
    diags
        .into_iter()
        .map(|d| match d.code {
            Some(code) => format!("warning[{code}]: {}", d.message),
            None => format!("warning: {}", d.message),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[wasm_bindgen]
pub fn explain_code(code: &str) -> String {
    match izel_diagnostics::lookup_code(code.trim()) {
        Some(entry) => format!(
            "{} [{}]: {}\n\n{}",
            entry.code,
            entry.category.as_str(),
            entry.title,
            entry.explanation
        ),
        None => format!("Unknown diagnostic code '{}'.", code.trim()),
    }
}

#[cfg(test)]
mod tests {
    use super::{repl_eval, run_playground};

    #[test]
    fn repl_eval_rejects_empty_source() {
        let output = repl_eval("   \n\t");
        assert!(output.contains("error: source is empty"));
    }

    #[test]
    fn repl_eval_reports_success_for_valid_source() {
        let output = repl_eval("forge main() -> i32 { 42 }");
        assert!(output.contains("Status: typecheck passed"));
    }

    #[test]
    fn run_playground_executes_hello_world() {
        let src = r#"draw std/io

forge main() -> int {
    println("Hello from Izel playground")
    give 0
}"#;
        let json = run_playground(src);
        assert!(json.contains("\"runtime_ok\":true"), "{json}");
        assert!(json.contains("Hello from Izel playground\\n"), "{json}");
    }

    #[test]
    fn run_playground_executes_fibonacci() {
        let src = r#"draw std/io

forge fib(n: i32) -> i32 {
    given n <= 1 {
        give n
    }
    give fib(n - 1) + fib(n - 2)
}

forge main() -> int {
    println_int(fib(10))
    give 0
}"#;
        let json = run_playground(src);
        assert!(json.contains("\"runtime_ok\":true"), "{json}");
        assert!(json.contains("\"stdout\":\"55\\n\""), "{json}");
    }

    #[test]
    fn run_playground_executes_collections() {
        let src = r#"draw std/io
draw std::collections::*

forge main() -> int {
    let ~v = Vec::new()
    v.push(17)
    v.push(25)
    println_int(v.len())
    give 0
}"#;
        let json = run_playground(src);
        assert!(json.contains("\"runtime_ok\":true"), "{json}");
        assert!(json.contains("\"stdout\":\"2\\n\""), "{json}");
    }

    #[test]
    fn run_playground_executes_witness_pipeline() {
        let src = r#"draw std/io

shape DemoWitness {}

@proof forge prove_shape() -> Witness<DemoWitness> {
    Witness::<DemoWitness>::new()
}

forge verified_metric(n: i32, _w: Witness<DemoWitness>) -> i32 {
    give n - 3
}

forge main() -> int {
    let w = prove_shape()
    println_int(verified_metric(103, w))
    give 0
}"#;
        let json = run_playground(src);
        assert!(json.contains("\"runtime_ok\":true"), "{json}");
        assert!(json.contains("\"stdout\":\"100\\n\""), "{json}");
    }

    #[test]
    fn run_playground_executes_zone_arena() {
        let src = r#"draw std/io

shape FrameMetric {
    samples: i32,
    total_ms: i32,
}

forge average_ms(m: FrameMetric) -> i32 {
    given m.samples <= 0 {
        give 0
    }
    give m.total_ms / m.samples
}

forge main() -> int {
    let ~summary = 0
    zone telemetry_arena {
        let m1 = FrameMetric { samples: 4, total_ms: 64 }
        let m2 = FrameMetric { samples: 5, total_ms: 125 }
        summary = average_ms(m1) + average_ms(m2)
    }
    println_int(summary)
    give 0
}"#;
        let json = run_playground(src);
        assert!(json.contains("\"runtime_ok\":true"), "{json}");
        assert!(json.contains("\"stdout\":\"41\\n\""), "{json}");
    }

    #[test]
    fn run_playground_executes_ward_shapes() {
        let src = r#"draw std/io

ward geometry {
    shape Rect {
        width: i32,
        height: i32,
    }

    forge area(r: Rect) -> i32 {
        give r.width * r.height
    }

    forge perimeter(r: Rect) -> i32 {
        give 2 * (r.width + r.height)
    }
}

forge main() -> int {
    let box_a = geometry::Rect { width: 12, height: 8 }
    println_int(geometry::area(box_a))
    let box_b = geometry::Rect { width: 12, height: 8 }
    println_int(geometry::perimeter(box_b))
    give 0
}"#;
        let json = run_playground(src);
        assert!(json.contains("\"runtime_ok\":true"), "{json}");
        assert!(json.contains("\"stdout\":\"96\\n40\\n\""), "{json}");
    }

    #[test]
    fn run_playground_guards_infinite_loops() {
        let src = r#"forge main() -> int {
    loop {
        let x = 1
    }
    give 0
}"#;
        let json = run_playground(src);
        assert!(json.contains("\"runtime_ok\":false"), "{json}");
        assert!(json.contains("step limit"), "{json}");
    }

    #[test]
    fn inspect_ast_lists_declarations_and_effects() {
        let src = "draw std/io\nshape Point { x: i32, y: i32 }\nforge main() -> int { give 0 }";
        let report = super::inspect_ast(src);
        assert!(report.contains("Declarations: 3"), "report: {report}");
        assert!(report.contains("draw std/io"), "report: {report}");
        assert!(
            report.contains("shape Point (2 field(s))"),
            "report: {report}"
        );
        assert!(
            report.contains("forge main(0 param(s))"),
            "report: {report}"
        );
    }

    #[test]
    fn run_playground_executes_std_path_hash_and_json() {
        let path_src = r#"draw std/io
draw std/path

forge main() -> int {
    let p = "/workspace/src/main.iz"
    println_int(path_depth(p))
    println_int(path_basename_offset(p))
    println_int(path_ext_offset(p))
    println(path_has_ext(p))
    give 0
}"#;
        let path_out = run_playground(path_src);
        assert!(
            path_out.contains("\"runtime_ok\":true"),
            "path_out: {path_out}"
        );
        assert!(
            path_out.contains("3\\n15\\n19\\ntrue"),
            "path_out: {path_out}"
        );

        let hash_src = r#"draw std/io
draw std/hash

forge main() -> int {
    let h1 = fnv1a_32_str("izel")
    let h2 = djb2_str("izel")
    println_int(hash_combine(h1, h2))
    println_int(hash_str_nonneg("izel"))
    give 0
}"#;
        let hash_out = run_playground(hash_src);
        assert!(
            hash_out.contains("\"runtime_ok\":true"),
            "hash_out: {hash_out}"
        );
        assert!(
            hash_out.contains("\"stdout\":\"-461291867\\n282409491\\n\""),
            "hash_out: {hash_out}"
        );

        let json_src = r#"draw std/io
draw std/json

forge main() -> int {
    let doc = "{\"name\":\"izel\",\"version\":17,\"active\":true}"
    println(json_is_valid(doc))
    println_int(json_object_len(doc))
    println_int(json_get_int_or(doc, "version", 0))
    println(json_get_bool_or(doc, "active", false))
    give 0
}"#;
        let json_out = run_playground(json_src);
        assert!(
            json_out.contains("\"runtime_ok\":true"),
            "json_out: {json_out}"
        );
        assert!(
            json_out.contains("true\\n3\\n17\\ntrue"),
            "json_out: {json_out}"
        );
    }

    #[test]
    fn run_playground_allows_user_defined_len_shadowing() {
        let src = r#"draw std/io

forge len(x: int) -> int {
    give x + 42
}

forge main() -> int {
    println_int(len(8))
    give 0
}"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out: {out}");
        assert!(out.contains("\"stdout\":\"50\\n\""), "out: {out}");
    }

    #[test]
    fn wasm_playground_executes_std_bytes_and_std_csv() {
        let src = r#"
draw std/io
draw std/bytes
draw std/csv

forge main() -> int {
    println(bytes_hex_is_valid("deadBEEF"))
    println_int(bytes_hex_decode_byte("deadBEEF", 0))
    println(bytes_eq_const_time("izel", "izel"))
    println_int(bytes_pack_u16_be(18, 52))
    let csv = "k,v\n1,\"a,b\"\n2,42\n"
    println(csv_is_valid(csv))
    println_int(csv_row_count(csv))
    println_int(csv_field_count(csv, 1))
    println_int(csv_field_get_int_or(csv, 2, 1, -1))
    give 0
}
"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "output: {out}");
        assert!(
            out.contains("true\\n222\\ntrue\\n4660\\ntrue\\n3\\n2\\n42\\n"),
            "unexpected stdout: {out}"
        );
    }

    #[test]
    fn wasm_playground_guards_vec_get_bounds_and_preserves_i64_call_args() {
        let src = r#"
draw std/io

forge echo_i64(x: i64) -> i64 {
    give x
}

forge main() -> int {
    let ~v = Vec::new()
    v.push(10)
    println(v.get(-1))
    println_int(echo_i64(5000000000))
    give 0
}
"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "output: {out}");
        assert!(
            out.contains("nil\\n5000000000\\n"),
            "unexpected stdout: {out}"
        );
    }

    #[test]
    fn wasm_playground_executes_std_base64_and_std_url() {
        let src = r#"
draw std/io
draw std/base64
draw std/url

forge main() -> int {
    println(b64_is_valid("SXplbA=="))
    println_int(b64_decoded_len("SXplbA=="))
    println_int(b64_decode_byte_at("SXplbA==", 0))
    println(url_pct_is_valid("hello%20world%21"))
    let u = "https://user:pw@example.com:8443/v1/items?q=1#top"
    println_int(url_port(u))
    println_int(url_query_offset(u))
    give 0
}
"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out: {out}");
        assert!(
            out.contains("\"stdout\":\"true\\n4\\n73\\ntrue\\n8443\\n42\\n\""),
            "out: {out}"
        );
    }

    #[test]
    fn wasm_playground_executes_std_semver_and_std_uuid() {
        let src = r#"
draw std/io
draw std/semver
draw std/uuid

forge main() -> int {
    println(semver_is_valid("1.2.3-rc.1+build.42"))
    println_int(semver_major("1.2.3-rc.1+build.42"))
    println_int(semver_compare("1.2.3-rc.1", "1.2.3"))
    println(semver_is_compatible("1.2.0", "1.9.4"))
    let u = "550e8400-e29b-41d4-a716-446655440000"
    println(uuid_is_valid(u))
    println_int(uuid_version(u))
    println_int(uuid_variant(u))
    println_int(uuid_byte_at(u, 0))
    give 0
}
"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out: {out}");
        assert!(
            out.contains("\"stdout\":\"true\\n1\\n-1\\ntrue\\ntrue\\n4\\n1\\n85\\n\""),
            "out: {out}"
        );
    }

    #[test]
    fn wasm_playground_executes_std_toml_and_std_glob() {
        let src = r##"
draw std/io
draw std/toml
draw std/glob

forge main() -> int {
    let doc = "[package]\nname = \"izel\"\nver = 21\nactive = true\n"
    println(toml_is_valid(doc))
    println_int(toml_section_count(doc))
    println_int(toml_get_int_or(doc, "ver", -1))
    println(toml_get_bool_or(doc, "active", false))
    println(glob_match("src/*.iz", "src/main.iz"))
    println(glob_match_path("src/**/*.iz", "src/a/b/main.iz"))
    println(glob_has_meta("*.iz"))
    give 0
}
"##;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out: {out}");
        assert!(
            out.contains("\"stdout\":\"true\\n1\\n21\\ntrue\\ntrue\\ntrue\\ntrue\\n\""),
            "out: {out}"
        );
    }

    #[test]
    fn wasm_playground_executes_std_datetime_and_std_ip() {
        let src = r##"
draw std/io
draw std/datetime
draw std/ip

forge main() -> int {
    let ts = "2024-02-29T12:30:45Z"
    println(datetime_is_valid(ts))
    println_int(datetime_year(ts))
    println_int(datetime_day_of_year(2024, 2, 29))
    println_int(datetime_weekday(2024, 2, 29))
    println(ip_is_valid_v4("10.0.0.42"))
    println(ip_v4_is_private("10.0.0.42"))
    println(ip_v4_in_cidr("10.0.0.42", "10.0.0.0/8"))
    println(ip_is_valid_v6("2001:db8::1"))
    give 0
}
"##;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out: {out}");
        assert!(
            out.contains("\"stdout\":\"true\\n2024\\n60\\n4\\ntrue\\ntrue\\ntrue\\ntrue\\n\""),
            "out: {out}"
        );
    }

    #[test]
    fn wasm_playground_executes_std_regex_and_std_crypto() {
        let src = r##"
draw std/io
draw std/regex
draw std/crypto

forge main() -> int {
    println(regex_is_valid("^[a-z]+-[0-9]+$"))
    println(regex_is_match("^[a-z]+-[0-9]+$", "izel-230"))
    println_int(regex_find_start("\\d+", "release 230 ready"))
    println_int(regex_count("[a-z]+", "one 2 two 3 three"))
    println_int(crc32_str("123456789"))
    println(crypto_ct_eq("izel", "izel"))
    println(crypto_luhn_is_valid("79927398713"))
    println(sha256_matches_hex("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"))
    give 0
}
"##;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out: {out}");
        assert!(
            out.contains("\"stdout\":\"true\\ntrue\\n8\\n3\\n3421780262\\ntrue\\ntrue\\ntrue\\n\""),
            "out: {out}"
        );
    }

    #[test]
    fn wasm_playground_executes_std_args_and_std_process() {
        let src = r##"
draw std/io
draw std/args
draw std/process

forge main() -> int {
    println_int(args_count())
    println(args_program())
    println(args_has_flag("--mode"))
    println_int(args_find_flag("--mode"))
    println_int(args_positional_count())
    println_int(proc_pid())
    println(proc_is_ok(0))
    println(proc_is_error(1))
    println(proc_is_signaled(137))
    println_int(proc_signal_num(137))
    println(proc_run_ok("true"))
    println_int(proc_run("false"))
    println(check_oob(999))
    println(check_oob(-1))
    give 0
}

forge check_oob(idx: int) -> str {
    give args_raw_get(idx)
}
"##;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out: {out}");
        assert!(
            out.contains("\"stdout\":\"4\\nizel-playground\\ntrue\\n1\\n2\\n1000\\ntrue\\ntrue\\ntrue\\n9\\ntrue\\n1\\n\\n\\n\""),
            "out: {out}"
        );
    }

    #[test]
    fn run_playground_supports_std_net_preset() {
        let src = r#"
draw std/io
draw std/net
forge main() -> int {
    let u1 = net_udp_bind("127.0.0.1:0");
    let u2 = net_udp_bind("127.0.0.1:0");
    let p2 = net_udp_local_port(u2);
    let sent = net_udp_send_to_port(u1, "127.0.0.1", p2, "hello-net");
    let msg = net_udp_recv(u2, 64, 100);
    println(msg);
    println_int(sent);
    net_free_str(msg);
    let _c1 = net_udp_close(u1);
    let _c2 = net_udp_close(u2);
    give 0;
}
"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out={out}");
        assert!(out.contains("hello-net"), "out={out}");
        assert!(out.contains("9"), "out={out}");
    }

    #[test]
    fn run_playground_supports_std_sync_preset() {
        let src = r#"
draw std/io
draw std/sync
forge main() -> int {
    let a = sync_atomic_new(10);
    let ok = sync_atomic_cas(a, 10, 25);
    let prev = sync_atomic_fetch_add(a, 17);
    let cur = sync_atomic_load(a);
    let _fa = sync_atomic_free(a);
    let ch = sync_chan_new();
    let _s = sync_chan_send(ch, cur);
    let got = sync_chan_recv(ch, 50);
    let _fc = sync_chan_free(ch);
    given ok && prev == 25 && got == 42 {
        println("SYNC_OK_42");
    }
    give 0;
}
"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out={out}");
        assert!(out.contains("SYNC_OK_42"), "out={out}");
    }

    #[test]
    fn run_playground_supports_std_thread_preset() {
        let src = r#"
draw std/io
draw std/sync
draw std/thread
forge main() -> int {
    let a = sync_atomic_new(0);
    let w1 = thread_spawn_add(a, 3, 20);
    let w2 = thread_spawn_add(a, 4, 20);
    let _j1 = thread_join(w1);
    let _j2 = thread_join(w2);
    let total = sync_atomic_load(a);
    let _fa = sync_atomic_free(a);
    given thread_available_parallelism() >= 1 && total == 140 {
        println("THREAD_OK_140");
    }
    give 0;
}
"#;
        let out = run_playground(src);
        assert!(out.contains("\"runtime_ok\":true"), "out={out}");
        assert!(out.contains("THREAD_OK_140"), "out={out}");
    }

    #[test]
    fn wasm_format_lint_and_explain_work() {
        use super::{explain_code, format_izel, lint_izel};
        let formatted = format_izel("forge main()->i32{give 0;}");
        assert_eq!(formatted, format_izel(&formatted));

        let lint_out = lint_izel(
            "draw unused_mod;\nforge badName() -> i32 !io {\n    let dead: i32 = 1;\n    give 0;\n}\n",
        );
        assert!(lint_out.contains("warning[W0001]:"));
        assert!(lint_out.contains("warning[W0009]:"));
        assert!(lint_out.contains("warning[W0010]:"));
        assert!(lint_out.contains("warning[W0011]:"));

        let exp = explain_code("E0301");
        assert!(exp.contains("E0301 [typeck]: Type mismatch"));
    }
}

#[cfg(test)]
mod v0630_tests {
    use super::{run_playground, Evaluator};
    use izel_parser::ast::{Expr, Literal, Type};

    #[test]
    fn test_v0630_wasm_cast_semantics() {
        // Large integer cast to f32 rounds through IEEE-754 single precision.
        let r1 = run_playground("forge main() { println(16777217 as f32) }");
        assert!(r1.contains("16777216"), "expected f32 rounding, got: {r1}");

        // bool -> float is rejected by both typeck and the evaluator.
        let r2 = run_playground("forge main() { println(true as f64) }");
        assert!(
            r2.contains("\"ok\":false") && r2.contains("Cannot cast"),
            "expected bool->f64 rejection, got: {r2}"
        );

        let empty_mod = izel_parser::ast::Module { items: vec![] };
        let mut ev = Evaluator::new(&empty_mod);
        let bool_to_f64 = Expr::Cast(
            Box::new(Expr::Literal(Literal::Bool(true))),
            Type::Prim("f64".to_string()),
        );
        let err_bf = ev.eval_expr(&bool_to_f64).err().expect("expected error");
        assert!(
            err_bf.contains("Cannot cast value to 'f64'"),
            "expected evaluator bool->f64 error, got: {err_bf}"
        );

        // Non-primitive cast targets error instead of silently passing through.
        let opt_cast = Expr::Cast(
            Box::new(Expr::Literal(Literal::Int(1))),
            Type::Optional(Box::new(Type::Prim("int".to_string()))),
        );
        let err_opt = ev.eval_expr(&opt_cast).err().expect("expected error");
        assert!(
            err_opt.contains("Cannot cast value to unsupported target type"),
            "expected unsupported cast target error, got: {err_opt}"
        );
    }

    #[test]
    fn test_v0640_wasm_saturating_float_to_int_casts() {
        let module = izel_parser::ast::Module { items: vec![] };
        let mut ev = Evaluator::new(&module);
        let mut eval_int = |f: f64, ty: &str| -> i128 {
            let expr = Expr::Cast(
                Box::new(Expr::Literal(Literal::Float(f))),
                Type::Prim(ty.to_string()),
            );
            match ev.eval_expr(&expr) {
                Ok(super::ControlFlow::Value(super::Value::Int(n))) => n,
                _ => panic!("expected Value::Int for {f} as {ty}"),
            }
        };
        assert_eq!(eval_int(300.0, "u8"), 255);
        assert_eq!(eval_int(-5.0, "u8"), 0);
        assert_eq!(eval_int(200.0, "i8"), 127);
        assert_eq!(eval_int(-200.0, "i8"), -128);
        assert_eq!(eval_int(1e12, "i32"), i32::MAX as i128);
        assert_eq!(eval_int(-1e12, "u16"), 0);
        assert_eq!(eval_int(1e12, "u32"), u32::MAX as i128);
        assert_eq!(eval_int(1e30, "i64"), i64::MAX as i128);
        assert_eq!(eval_int(42.9, "u64"), 42);
        assert_eq!(eval_int(42.9, "i16"), 42);
        assert_eq!(eval_int(42.9, "i128"), 42);
        assert_eq!(eval_int(42.9, "u128"), 42);
        assert_eq!(eval_int(-5.0, "usize"), 0);
        assert_eq!(eval_int(1e30, "usize"), u64::MAX as i128);
        assert_eq!(eval_int(-5.7, "isize"), -5);
        assert_eq!(eval_int(1e30, "isize"), i64::MAX as i128);
    }
}

fn format_bytes_literal(bytes: &[u8]) -> String {
    let mut out = String::from("b\"");
    for &b in bytes {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\x{:02x}", b)),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
#[test]
fn test_v0850_wasm_bytestr_preserves_raw_bytes() {
    let raw = vec![0x80, 0xff, b'A', b'\\', b'"', b'\n', b'\r', b'\t'];
    let val = eval_literal(&Literal::ByteStr(raw.clone()));
    assert_eq!(val, Value::Bytes(raw));
    assert_eq!(val.display_text(), "b\"\\x80\\xffA\\\\\\\"\\n\\r\\t\"");
}

#[cfg(test)]
#[test]
fn test_v0860_wasm_bytes_len_byte_at_cmp_index() {
    let src = r#"
forge main() -> int {
    let b = b"\x80\xffA"
    let n = len(b)
    let first = byte_at(b, 0)
    let oob = byte_at(b, 9)
    let lt = b"\x01" < b"\x02"
    let gt = b"\x80" > b"\x7f"
    println(n)
    println(first)
    println(oob)
    println(lt)
    println(gt)
    give 0
}
"#;
    let out = run_playground(src);
    assert!(out.contains("\"ok\":true"), "{out}");
    assert!(out.contains("\"runtime_ok\":true"), "{out}");
    assert!(
        out.contains("\"stdout\":\"3\\n128\\n-1\\ntrue\\ntrue\\n\""),
        "{out}"
    );

    let empty_mod = Module { items: vec![] };
    let mut interp = Evaluator::new(&empty_mod);
    let idx_ok = Expr::Index(
        Box::new(Expr::Literal(Literal::ByteStr(vec![0x80, 0xff]))),
        Box::new(Expr::Literal(Literal::Int(1))),
    );
    match interp.eval_expr(&idx_ok) {
        Ok(ControlFlow::Value(v)) => assert_eq!(v, Value::Int(255)),
        _ => panic!("expected Value(Int(255))"),
    }
    let idx_oob = Expr::Index(
        Box::new(Expr::Literal(Literal::ByteStr(vec![0x80]))),
        Box::new(Expr::Literal(Literal::Int(2))),
    );
    match interp.eval_expr(&idx_oob) {
        Err(err) => assert!(err.contains("out of bounds for bytes of length 1"), "{err}"),
        Ok(_) => panic!("expected out-of-bounds error"),
    }
}

#[test]
fn test_v0870_wasm_bytes_concat() {
    let code = r#"
forge main() -> i32 {
    let a = b"\x01\x02"
    let b = b"\x03\x04"
    let c = a + b
    println(len(c))
    println(byte_at(c, 0))
    println(byte_at(c, 3))
    give 0
}
"#;
    let raw = run_playground(code);
    assert!(raw.contains("\"ok\":true"), "unexpected failure: {raw}");
    assert!(raw.contains("4\\n1\\n4\\n"), "unexpected stdout: {raw}");
}

#[test]
fn test_v0880_wasm_float_rem() {
    let code = r#"
forge main() -> i32 {
    let r = 5.5 % 2.0
    println(r)
    give 0
}
"#;
    let raw = run_playground(code);
    assert!(raw.contains("\"ok\":true"), "unexpected failure: {raw}");
    assert!(raw.contains("1.5\\n"), "unexpected stdout: {raw}");

    let zero_code = r#"
forge main() -> i32 {
    let r = 5.5 % 0.0
    println(r)
    give 0
}
"#;
    let zero_raw = run_playground(zero_code);
    assert!(
        zero_raw.contains("remainder by zero"),
        "expected zero rem error: {zero_raw}"
    );

    let empty_mod = ast::Module { items: vec![] };
    let mut interp = Evaluator::new(&empty_mod);
    let non_finite = Expr::Binary(
        BinaryOp::Rem,
        Box::new(Expr::Literal(Literal::Float(f64::INFINITY))),
        Box::new(Expr::Literal(Literal::Float(2.0))),
    );
    match interp.eval_expr(&non_finite) {
        Err(err) => assert!(err.contains("non-finite float remainder"), "{err}"),
        Ok(_) => panic!("expected non-finite float remainder error"),
    }
}

#[cfg(test)]
#[test]
fn test_v0890_wasm_pipeline_and_float_div_guards() {
    let src = r#"
forge add(a: i32, b: i32) -> i32 { give a + b }
forge double(x: i32) -> i32 { give x * 2 }
forge main() -> i32 {
    let v = 5 |> double |> add(3)
    println_int(v)
    give 0
}
"#;
    let out = run_playground(src);
    assert!(
        out.contains("13"),
        "expected pipeline output 13, got: {out}"
    );

    let div_zero = r#"
forge main() -> i32 {
    let x = 1.0 / 0.0
    println(x)
    give 0
}
"#;
    let err_out = run_playground(div_zero);
    assert!(
        err_out.contains("division by zero")
            || err_out.contains("non-finite")
            || err_out.contains("error"),
        "expected float division by zero guard, got: {err_out}"
    );
}

#[test]
fn test_v0900_wasm_float_overflow_guards_and_pipeline_i64_width() {
    let src_add = r#"
forge main() -> i32 {
    let x = 1.0e308 + 1.0e308
    give 0
}
"#;
    assert!(run_playground(src_add).contains("non-finite float addition"));

    let src_sub = r#"
forge main() -> i32 {
    let x = -1.0e308 - 1.0e308
    give 0
}
"#;
    assert!(run_playground(src_sub).contains("non-finite float subtraction"));

    let src_mul = r#"
forge main() -> i32 {
    let x = 1.0e308 * 2.0
    give 0
}
"#;
    assert!(run_playground(src_mul).contains("non-finite float multiplication"));

    let src_pipe_i64 = r#"
forge add_big(a: i64, b: i64) -> i64 {
    give a + b
}
forge main() -> i32 {
    let res = 1 |> add_big(1000000 * 1000000)
    println_int(res)
    give 0
}
"#;
    let out = run_playground(src_pipe_i64);
    assert!(
        out.contains("1000000000001"),
        "expected 1000000000001, got: {out}"
    );
}

#[test]
fn test_v0910_wasm_nested_assign_pipeline_lhs_i64() {
    let src_nested = r#"
shape Inner { val: i32 }
shape Outer { inner: Inner }
forge main() -> i32 {
    let ~o = Outer { inner: Inner { val: 1 } }
    o.inner.val = 42
    println_int(o.inner.val)
    give 0
}
"#;
    let out = run_playground(src_nested);
    assert!(
        out.contains("42"),
        "expected nested struct assign 42, got: {out}"
    );

    let src_unknown = r#"
shape Boxed { val: i32 }
forge main() -> i32 {
    let ~b = Boxed { val: 1 }
    b.missing = 2
    give 0
}
"#;
    let out_unk = run_playground(src_unknown);
    assert!(
        out_unk.contains("unknown struct field"),
        "expected unknown struct field error, got: {out_unk}"
    );

    let src_pipe_lhs = r#"
forge id_i64(a: i64) -> i64 {
    give a + 1
}
forge main() -> i32 {
    let res = (1000000 * 1000000) |> id_i64
    println_int(res)
    give 0
}
"#;
    let out_pipe = run_playground(src_pipe_lhs);
    assert!(
        out_pipe.contains("1000000000001"),
        "expected 1000000000001, got: {out_pipe}"
    );
}

#[test]
fn test_v0920_wasm_single_eval_assign_and_receiver_method_width() {
    let src_assign = r#"
forge next_idx() -> int {
    println("tick")
    give 0
}
forge main() -> int {
    let ~row = Vec::new()
    row.push(10)
    let ~grid = Vec::new()
    grid.push(row)
    grid[next_idx()][0] = 99
    println_int(grid[0][0])
    give 0
}
"#;
    let mut lexer = izel_lexer::Lexer::new(src_assign, izel_span::SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let is_eof = tok.kind == izel_lexer::TokenKind::Eof;
        tokens.push(tok);
        if is_eof {
            break;
        }
    }
    let mut parser = izel_parser::Parser::new(tokens, src_assign.to_string());
    let cst = parser.parse_source_file();
    let lowerer = izel_ast_lower::Lowerer::new(src_assign);
    let ast = lowerer.lower_module(&cst);
    let mut interp = Evaluator::new(&ast);
    let code = interp.run_main().expect("single-eval nested Vec assign");
    assert_eq!(code, 0);
    assert_eq!(
        interp.stdout, "tick\n99\n",
        "next_idx must be evaluated only once"
    );

    let src_methods = r#"
shape Small { x: i32 }
shape Big { x: i64 }
impl Small {
    forge add(self, v: i32) -> i32 {
        give self.x + v
    }
}
impl Big {
    forge add(self, v: i64) -> i64 {
        give self.x + v
    }
}
forge main() -> int {
    let b = Big { x: 1000000000000 }
    let r1 = b.add(500000000000)
    let r2 = 500000000000 |> b.add()
    println_int((r1 - 1499999999990) as int)
    println_int((r2 - 1499999999990) as int)
    give 0
}
"#;
    let out_m = run_playground(src_methods);
    assert!(
        out_m.contains("\"stdout\":\"10\\n10\\n\""),
        "expected receiver-aware i64 method & pipeline width, got: {out_m}"
    );
}

#[test]
fn test_v0930_wasm_receiver_eval_order_and_json_surrogate_key() {
    let src_method = r#"
shape Acc { base: i64 }
impl Acc {
    forge add_big(self, x: i64) -> i64 {
        give self.base + x
    }
}
forge make_acc() -> Acc {
    give Acc { base: 1 }
}
forge main() -> i32 {
    let a = make_acc().add_big(1000000 * 1000000)
    let b = (1000000 * 1000000) |> make_acc().add_big()
    println_int(a)
    println_int(b)
    give 0
}
"#;
    let out = run_playground(src_method);
    assert!(
        out.contains(r#""stdout":"1000000000001\n1000000000001\n""#),
        "expected both direct and pipelined chained receiver method i64 results, got: {out}"
    );

    // v0.94.0: pipeline evaluates lhs before receiver_expr, and Vec push/pop write back on Member receivers
    let src_vec_member = r#"
shape Boxed {
    items: Vec<i32>
}
forge main() -> i32 {
    let ~b = Boxed { items: Vec::new() }
    b.items.push(10)
    b.items.push(20)
    let popped = b.items.pop()
    println_int(b.items.len())
    println_int(popped)
    give 0
}
"#;
    let out_vm = run_playground(src_vec_member);
    assert!(out_vm.contains(r#"1\n20"#), "expected member Vec push/pop write-back, got: {out_vm}");
}

#[test]
fn test_v0950_wasm_pipeline_method_i64_width() {
    let src = r#"
shape Box64 { v: i64 }
impl Box64 {
    forge bump(self, x: i64) -> i64 {
        give self.v + x
    }
}
forge main() -> i32 {
    let b = Box64 { v: 1 }
    let r = 3000000000 |> b.bump()
    println_int(r)
    give 0
}
"#;
    let out = run_playground(src);
    assert!(out.contains("3000000001"), "expected i64 pipeline width via ::method lookup, got: {out}");
}

#[test]
fn test_v0960_wasm_array_repeat_and_self_mutating_push_pop() {
    let src = r#"
forge main() -> i32 {
    let a = [7; 3]
    println_int(a.len())
    let v = [10, 20, 30]
    v.push(v.pop())
    println_int(v.len())
    give 0
}
"#;
    let out = run_playground(src);
    assert!(out.contains("3\\n3"), "expected [7; 3] len 3 and v.push(v.pop()) len 3, got: {out}");

}

#[test]
fn test_v0980_custom_shape_push_pop_not_blocked_as_temp_vec() {
    let src = r#"
        shape Counter { val: int }
        impl Counter {
            forge push(self, x: int) -> int { give self.val + x; }
        }
        forge make_counter() -> Counter { give Counter { val: 10 }; }
        forge main() -> int {
            let r = make_counter().push(5);
            println(r);
            give 0;
        }
    "#;
    let out = run_playground(src);
    assert!(
        out.contains("15"),
        "expected custom shape push() to return 15, got: {out}"
    );
}

#[test]
fn test_v0970_rejects_invalidated_receiver_and_temp_vec_mutation() {
    let out1 = run_playground(
        r#"
forge main() -> i32 {
    let m = [[1]]
    m[0].push(m.pop().len())
    give 0
}
"#,
    );
    assert!(
        out1.contains("invalidated"),
        "expected invalidated receiver error, got: {out1}"
    );

    let out2 = run_playground(
        r#"
forge main() -> i32 {
    [1, 2].push(3)
    give 0
}
"#,
    );
    assert!(
        out2.contains("temporary Vec"),
        "expected temporary Vec mutation error, got: {out2}"
    );
}

#[test]
fn test_v0990_wasm_array_repeat_256_limit_and_push_writeback() {
    let ok = run_playground("forge main() -> i32 { let a = [1; 256]; give a.len(); }");
    assert!(ok.contains("256"), "expected 256: {ok}");
    let err = run_playground("forge main() -> i32 { let a = [1; 257]; give a.len(); }");
    assert!(err.contains("<= 256") || err.contains("invalid array repeat count"), "expected 256 limit error: {err}");
}
