#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use izel_parser::ast;

fn binary_op_prec(op: &ast::BinaryOp) -> u8 {
    match op {
        ast::BinaryOp::Pipeline => 1,
        ast::BinaryOp::Or => 2,
        ast::BinaryOp::And => 3,
        ast::BinaryOp::Eq | ast::BinaryOp::Ne => 4,
        ast::BinaryOp::Lt | ast::BinaryOp::Gt | ast::BinaryOp::Le | ast::BinaryOp::Ge => 5,
        ast::BinaryOp::BitOr => 6,
        ast::BinaryOp::BitXor => 7,
        ast::BinaryOp::BitAnd => 8,
        ast::BinaryOp::Shl | ast::BinaryOp::Shr => 9,
        ast::BinaryOp::Add | ast::BinaryOp::Sub => 10,
        ast::BinaryOp::Mul | ast::BinaryOp::Div | ast::BinaryOp::Rem => 11,
    }
}

fn format_byte_str_literal(bytes: &[u8]) -> String {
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

fn format_const_expr(expr: &ast::Expr) -> String {
    format_const_expr_prec(expr, 0, false)
}

fn format_const_expr_prec(expr: &ast::Expr, parent_prec: u8, is_rhs: bool) -> String {
    match expr {
        ast::Expr::Literal(ast::Literal::Int(n)) => n.to_string(),
        ast::Expr::Literal(ast::Literal::Float(f)) => f.to_string(),
        ast::Expr::Literal(ast::Literal::Bool(b)) => b.to_string(),
        ast::Expr::Literal(ast::Literal::Str(s)) => format!("{:?}", s),
        ast::Expr::Literal(ast::Literal::ByteStr(b)) => format_byte_str_literal(b),
        ast::Expr::Literal(ast::Literal::Nil) => "nil".to_string(),
        ast::Expr::Ident(name, _) => name.clone(),
        ast::Expr::Path(segs, args) => {
            let base = segs.join("::");
            if args.is_empty() {
                base
            } else {
                let formatted_args: Vec<String> = args.iter().map(format_generic_arg).collect();
                format!("{}::<{}>", base, formatted_args.join(", "))
            }
        }
        ast::Expr::Array(elems) => {
            let items: Vec<String> = elems.iter().map(format_const_expr).collect();
            format!("[{}]", items.join(", "))
        }
        ast::Expr::ArrayRepeat(val, count) => {
            format!("[{}; {}]", format_const_expr(val), format_const_expr(count))
        }
        ast::Expr::Call(callee, args) => {
            let rendered_callee = format_const_expr_prec(callee, 14, false);
            let rendered_args: Vec<String> = args
                .iter()
                .map(|a| match &a.label {
                    Some(label) => format!("{}: {}", label, format_const_expr(&a.value)),
                    None => format_const_expr(&a.value),
                })
                .collect();
            format!("{}({})", rendered_callee, rendered_args.join(", "))
        }
        ast::Expr::Member(obj, field, _) => {
            format!("{}.{}", format_const_expr_prec(obj, 14, false), field)
        }
        ast::Expr::Index(obj, idx) => {
            format!(
                "{}[{}]",
                format_const_expr_prec(obj, 14, false),
                format_const_expr(idx)
            )
        }
        ast::Expr::StructLiteral { path, fields } => {
            let ty_name = format_type(path);
            if fields.is_empty() {
                format!("{} {{}}", ty_name)
            } else {
                let rendered_fields: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, format_const_expr(v)))
                    .collect();
                format!("{} {{ {} }}", ty_name, rendered_fields.join(", "))
            }
        }
        ast::Expr::Unary(
            op @ (ast::UnaryOp::Neg
            | ast::UnaryOp::Not
            | ast::UnaryOp::BitNot
            | ast::UnaryOp::Deref
            | ast::UnaryOp::Ref(_)),
            inner,
        ) => {
            let sym = match op {
                ast::UnaryOp::Neg => "-",
                ast::UnaryOp::Not => "not ",
                ast::UnaryOp::BitNot => "~",
                ast::UnaryOp::Deref => "*",
                ast::UnaryOp::Ref(true) => "&~",
                ast::UnaryOp::Ref(false) => "&",
            };
            let formatted = format_const_expr_prec(inner, 13, false);
            if matches!(inner.as_ref(), ast::Expr::Unary(inner_op, _) if inner_op == op) {
                format!("{}({})", sym, formatted)
            } else {
                format!("{}{}", sym, formatted)
            }
        }
        ast::Expr::Binary(op, lhs, rhs) => {
            let prec = binary_op_prec(op);
            let inner = format!(
                "{} {} {}",
                format_const_expr_prec(lhs, prec, false),
                format_binary_op(op),
                format_const_expr_prec(rhs, prec, true)
            );
            if prec < parent_prec || (is_rhs && prec == parent_prec) {
                format!("({})", inner)
            } else {
                inner
            }
        }
        ast::Expr::Cast(inner, ty) => {
            let formatted = format!(
                "{} as {}",
                format_const_expr_prec(inner, 12, false),
                format_type(ty)
            );
            if 12 < parent_prec {
                format!("({})", formatted)
            } else {
                formatted
            }
        }
        ast::Expr::WitnessNew(arg) => format!("Witness::<{}>::new()", format_generic_arg(arg)),
        ast::Expr::Raw(inner) => {
            let formatted = format!("raw {}", format_const_expr_prec(inner, 13, false));
            if parent_prec > 12 {
                format!("({formatted})")
            } else {
                formatted
            }
        }
        ast::Expr::Tide(inner) => {
            let formatted = format!("tide {}", format_const_expr_prec(inner, 13, false));
            if parent_prec > 12 {
                format!("({formatted})")
            } else {
                formatted
            }
        }
        ast::Expr::Cascade { expr, context } => {
            let base = format!("{}?", format_const_expr_prec(expr, 13, false));
            let formatted = if let Some(ctx) = context {
                format!("{} : {}", base, format_const_expr_prec(ctx, 0, false))
            } else {
                base
            };
            if parent_prec > 12 {
                format!("({formatted})")
            } else {
                formatted
            }
        }
        ast::Expr::Given {
            cond, else_expr, ..
        } => {
            let head = format!("given {} {{ ... }}", format_const_expr_prec(cond, 0, false));
            let formatted = if let Some(else_e) = else_expr {
                format!("{} else {}", head, format_const_expr_prec(else_e, 0, false))
            } else {
                head
            };
            if parent_prec > 0 {
                format!("({formatted})")
            } else {
                formatted
            }
        }
        _ => "_".to_string(),
    }
}

fn format_binary_op(op: &ast::BinaryOp) -> &'static str {
    match op {
        ast::BinaryOp::Add => "+",
        ast::BinaryOp::Sub => "-",
        ast::BinaryOp::Mul => "*",
        ast::BinaryOp::Div => "/",
        ast::BinaryOp::Rem => "%",
        ast::BinaryOp::Eq => "==",
        ast::BinaryOp::Ne => "!=",
        ast::BinaryOp::Lt => "<",
        ast::BinaryOp::Gt => ">",
        ast::BinaryOp::Le => "<=",
        ast::BinaryOp::Ge => ">=",
        ast::BinaryOp::And => "and",
        ast::BinaryOp::Or => "or",
        ast::BinaryOp::BitAnd => "&",
        ast::BinaryOp::BitOr => "|",
        ast::BinaryOp::BitXor => "^",
        ast::BinaryOp::Shl => "<<",
        ast::BinaryOp::Shr => ">>",
        ast::BinaryOp::Pipeline => "|>",
    }
}

fn format_generic_arg(arg: &ast::GenericArg) -> String {
    match arg {
        ast::GenericArg::Type(t) => format_type(t),
        ast::GenericArg::Expr(e) => format_const_expr(e),
    }
}

/// Formats an AST type into readable Izel source syntax.
pub fn format_type(ty: &ast::Type) -> String {
    match ty {
        ast::Type::Prim(name) => name.clone(),
        ast::Type::Path(segments, args) => {
            if args.is_empty() {
                segments.join("::")
            } else {
                let rendered_args: Vec<String> = args.iter().map(format_generic_arg).collect();
                format!("{}<{}>", segments.join("::"), rendered_args.join(", "))
            }
        }
        ast::Type::Optional(inner) => format!("?{}", format_type(inner)),
        ast::Type::Cascade(inner) => format!("!{}", format_type(inner)),
        ast::Type::Pointer(inner, is_mut) => {
            if *is_mut {
                format!("*~{}", format_type(inner))
            } else {
                format!("*{}", format_type(inner))
            }
        }
        ast::Type::Slice(inner) => format!("[{}]", format_type(inner)),
        ast::Type::Witness(arg) => format!("Witness<{}>", format_generic_arg(arg)),
        ast::Type::SelfType => "Self".to_string(),
        ast::Type::Error => "<error>".to_string(),
        ast::Type::Function {
            params,
            ret,
            effects,
        } => {
            let ps: Vec<String> = params.iter().map(format_type).collect();
            let eff = if effects.is_empty() {
                String::new()
            } else {
                format!(" ! {}", effects.join(" + "))
            };
            format!("forge({}) -> {}{}", ps.join(", "), format_type(ret), eff)
        }
    }
}

/// Generates structured Markdown and HTML API documentation from the Izel AST.
pub struct DocGenerator {
    pub output: String,
    heading_level: usize,
}

impl Default for DocGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl DocGenerator {
    pub fn new() -> Self {
        Self {
            output: String::new(),
            heading_level: 2,
        }
    }

    fn heading_prefix(&self) -> String {
        "#".repeat(self.heading_level.min(6))
    }

    pub fn generate(&mut self, module: &ast::Module) -> String {
        self.output.clear();
        self.heading_level = 2;
        self.output.push_str("# Module Documentation\n\n");
        for item in &module.items {
            self.generate_item(item);
        }
        self.output.clone()
    }

    fn escape_html(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;")
    }

    /// Generate a standalone HTML documentation page matching Izel's Glacial Monograph theme.
    pub fn generate_html(&mut self, title: &str, module: &ast::Module) -> String {
        let md = self.generate(module);
        Self::render_markdown_html(title, &md)
    }

    pub fn render_markdown_html(title: &str, md: &str) -> String {
        let escaped_title = Self::escape_html(title);
        let mut body = String::new();
        let mut code_fence_len: usize = 0;
        let mut in_list = false;
        for line in md.lines() {
            let fence_ticks = line.bytes().take_while(|&b| b == b'`').count();
            if code_fence_len == 0 && fence_ticks >= 3 {
                if in_list {
                    body.push_str("</ul>\n");
                    in_list = false;
                }
                let lang = line[fence_ticks..].trim();
                if lang.is_empty() {
                    body.push_str("<pre><code>");
                } else {
                    body.push_str(&format!(
                        "<pre><code class=\"language-{}\">",
                        Self::escape_html(lang)
                    ));
                }
                code_fence_len = fence_ticks;
                continue;
            }
            if code_fence_len > 0 {
                if fence_ticks >= code_fence_len && line[fence_ticks..].trim().is_empty() {
                    body.push_str("</code></pre>\n");
                    code_fence_len = 0;
                    continue;
                }
                body.push_str(&Self::escape_html(line));
                body.push('\n');
                continue;
            }
            let hashes = line.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hashes) && line.as_bytes().get(hashes) == Some(&b' ') {
                let rest = &line[hashes + 1..];
                if in_list {
                    body.push_str("</ul>\n");
                    in_list = false;
                }
                body.push_str(&format!(
                    "<h{hashes}>{}</h{hashes}>\n",
                    Self::render_inline_html(rest)
                ));
            } else if let Some(rest) = line.strip_prefix("- ") {
                if !in_list {
                    body.push_str("<ul>\n");
                    in_list = true;
                }
                body.push_str(&format!("<li>{}</li>\n", Self::render_inline_html(rest)));
            } else if line.trim().is_empty() {
                if in_list {
                    body.push_str("</ul>\n");
                    in_list = false;
                }
            } else {
                if in_list {
                    body.push_str("</ul>\n");
                    in_list = false;
                }
                body.push_str(&format!("<p>{}</p>\n", Self::render_inline_html(line)));
            }
        }
        if in_list {
            body.push_str("</ul>\n");
        }
        if code_fence_len > 0 {
            body.push_str("</code></pre>\n");
        }
        format!(
            "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"UTF-8\"><title>{escaped_title}</title>\
            <style>body{{background:#F6F7F9;color:#0F1B2E;font-family:system-ui,sans-serif;max-width:78ch;margin:2rem auto;padding:0 1.25rem;}}\
            pre{{background:#0F1B2E;color:#E6EDF6;padding:1.25rem;overflow:auto;border-radius:4px;}}</style></head>\
            <body>{body}</body></html>"
        )
    }

    fn render_inline_html(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find('`') {
            out.push_str(&Self::escape_html(&rest[..start]));
            let after_start = &rest[start + 1..];
            if let Some(end) = after_start.find('`') {
                out.push_str("<code>");
                out.push_str(&Self::escape_html(&after_start[..end]));
                out.push_str("</code>");
                rest = &after_start[end + 1..];
            } else {
                out.push('`');
                rest = after_start;
            }
        }
        out.push_str(&Self::escape_html(rest));
        out
    }

    fn format_generics(params: &[ast::GenericParam]) -> String {
        if params.is_empty() {
            return String::new();
        }
        let items: Vec<String> = params
            .iter()
            .map(|gp| {
                if gp.bounds.is_empty() {
                    gp.name.clone()
                } else {
                    format!("{}: {}", gp.name, gp.bounds.join(" + "))
                }
            })
            .collect();
        format!("<{}>", items.join(", "))
    }

    fn format_forge_signature(&self, f: &ast::Forge) -> String {
        let generics = Self::format_generics(&f.generic_params);
        let params: Vec<String> = f
            .params
            .iter()
            .map(|p| {
                let mut s = format!("{}: {}", p.name, format_type(&p.ty));
                if p.is_variadic {
                    s.push_str("...");
                }
                if let Some(default) = &p.default_value {
                    s.push_str(&format!(" = {}", format_const_expr(default)));
                }
                s
            })
            .collect();
        let eff = if f.effects.is_empty() {
            String::new()
        } else {
            format!(" ! {}", f.effects.join(" + "))
        };
        let flow = if f.is_flow { "flow " } else { "" };
        format!(
            "{}forge {}{}({}) -> {}{}",
            flow,
            f.name,
            generics,
            params.join(", "),
            format_type(&f.ret_type),
            eff
        )
    }

    fn generate_item(&mut self, item: &ast::Item) {
        let hashes = self.heading_prefix();
        match item {
            ast::Item::Forge(f) => {
                self.output.push_str(&format!(
                    "{hashes} Forge: {}{}\n",
                    f.name,
                    Self::format_generics(&f.generic_params)
                ));
                self.output
                    .push_str(&format!("```iz\n{}\n```\n", self.format_forge_signature(f)));
                self.push_docs(&f.attributes);
                for req in &f.requires {
                    self.output
                        .push_str(&format!("- requires: `{}`\n", format_const_expr(req)));
                }
                for ens in &f.ensures {
                    self.output
                        .push_str(&format!("- ensures: `{}`\n", format_const_expr(ens)));
                }
                self.output.push('\n');
            }
            ast::Item::Shape(s) => {
                self.output.push_str(&format!(
                    "{hashes} Shape: {}{}\n",
                    s.name,
                    Self::format_generics(&s.generic_params)
                ));
                self.push_docs(&s.attributes);
                for field in &s.fields {
                    self.output.push_str(&format!(
                        "- `{}`: `{}`\n",
                        field.name,
                        format_type(&field.ty)
                    ));
                }
                for inv in &s.invariants {
                    self.output
                        .push_str(&format!("- invariant: `{}`\n", format_const_expr(inv)));
                }
                self.output.push('\n');
            }
            ast::Item::Scroll(sc) => {
                self.output
                    .push_str(&format!("{hashes} Scroll: {}\n", sc.name));
                self.push_docs(&sc.attributes);
                for v in &sc.variants {
                    if let Some(fields) = &v.fields {
                        let fs: Vec<String> = fields
                            .iter()
                            .map(|f| format!("{}: {}", f.name, format_type(&f.ty)))
                            .collect();
                        self.output
                            .push_str(&format!("- `{}({})`\n", v.name, fs.join(", ")));
                    } else {
                        self.output.push_str(&format!("- `{}`\n", v.name));
                    }
                }
                self.output.push('\n');
            }
            ast::Item::Weave(w) => {
                let parents = if w.parents.is_empty() {
                    String::new()
                } else {
                    let ps: Vec<String> = w.parents.iter().map(format_type).collect();
                    format!(" : {}", ps.join(" + "))
                };
                self.output
                    .push_str(&format!("{hashes} Weave: {}{}\n", w.name, parents));
                self.push_docs(&w.attributes);
                for assoc in &w.associated_types {
                    self.output.push_str(&format!("- type `{}`\n", assoc));
                }
                for m in &w.methods {
                    self.output
                        .push_str(&format!("- `{}`\n", self.format_forge_signature(m)));
                }
                self.output.push('\n');
            }
            ast::Item::Alias(a) => {
                self.output.push_str(&format!(
                    "{hashes} Alias: {}\n```iz\nalias {} = {}\n```\n",
                    a.name,
                    a.name,
                    format_type(&a.ty)
                ));
                self.push_docs(&a.attributes);
                self.output.push('\n');
            }
            ast::Item::Dual(d) => {
                self.output.push_str(&format!(
                    "{hashes} Dual: {}{}\n",
                    d.name,
                    Self::format_generics(&d.generic_params)
                ));
                self.push_docs(&d.attributes);
                self.heading_level += 1;
                for sub in &d.items {
                    self.generate_item(sub);
                }
                self.heading_level -= 1;
            }
            ast::Item::Ward(w) => {
                self.output
                    .push_str(&format!("{hashes} Ward: {}\n", w.name));
                self.push_docs(&w.attributes);
                self.heading_level += 1;
                for sub in &w.items {
                    self.generate_item(sub);
                }
                self.heading_level -= 1;
            }
            ast::Item::Impl(imp) => {
                let header = if let Some(weave) = &imp.weave {
                    format!(
                        "{hashes} Impl: {} for {}\n",
                        format_type(weave),
                        format_type(&imp.target)
                    )
                } else {
                    format!("{hashes} Impl: {}\n", format_type(&imp.target))
                };
                self.output.push_str(&header);
                self.push_docs(&imp.attributes);
                self.heading_level += 1;
                for sub in &imp.items {
                    self.generate_item(sub);
                }
                self.heading_level -= 1;
            }
            ast::Item::Static(st) => {
                let mut_prefix = if st.is_mut { "~" } else { "" };
                let init = st
                    .value
                    .as_ref()
                    .map(|v| format!(" = {}", format_const_expr(v)))
                    .unwrap_or_default();
                self.output.push_str(&format!(
                    "{hashes} Static: {}{}: {}{}\n",
                    mut_prefix,
                    st.name,
                    format_type(&st.ty),
                    init
                ));
                self.push_docs(&st.attributes);
                self.output.push('\n');
            }
            ast::Item::Bridge(b) => {
                let header = if let Some(abi) = &b.abi {
                    format!("{hashes} Bridge ({})\n", abi)
                } else {
                    format!("{hashes} Bridge\n")
                };
                self.output.push_str(&header);
                self.push_docs(&b.attributes);
                self.heading_level += 1;
                for sub in &b.items {
                    self.generate_item(sub);
                }
                self.heading_level -= 1;
            }
            ast::Item::Echo(e) => {
                let stmt_count = e.body.stmts.len() + usize::from(e.body.expr.is_some());
                self.output
                    .push_str(&format!("{hashes} Echo Block ({stmt_count} items)\n"));
                self.push_docs(&e.attributes);
                self.output.push('\n');
            }
            ast::Item::Macro(m) => {
                let params: Vec<String> = m
                    .params
                    .iter()
                    .map(|p| {
                        if p.is_variadic {
                            format!("{}...", p.name)
                        } else {
                            p.name.clone()
                        }
                    })
                    .collect();
                self.output.push_str(&format!(
                    "{hashes} Macro `{}`({})\n",
                    m.name,
                    params.join(", ")
                ));
                self.push_docs(&m.attributes);
                self.output.push('\n');
            }
            ast::Item::Draw(d) => {
                let path = d.path.join("/");
                let suffix = if d.is_wildcard { "/*" } else { "" };
                self.output
                    .push_str(&format!("{hashes} Import `{path}{suffix}`\n\n"));
            }
        }
    }

    fn push_docs(&mut self, attrs: &[ast::Attribute]) {
        for attr in attrs {
            if let Some(doc) = self.extract_doc(attr) {
                self.output.push_str(&format!("{}\n", doc));
            }
        }
    }

    fn extract_doc(&self, attr: &ast::Attribute) -> Option<String> {
        if attr.name == "doc" {
            if let Some(ast::Expr::Literal(ast::Literal::Str(s))) = attr.args.first() {
                return Some(s.clone());
            }
        }
        None
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v029_coverage_tests {
    use super::*;
    use izel_span::Span;

    #[test]
    fn test_generate_html_and_all_item_kinds() {
        let doc_attr = ast::Attribute {
            name: "doc".to_string(),
            args: vec![ast::Expr::Literal(ast::Literal::Str(
                "Summary <tag> & \"quote\"\n- item one\n- item two\n```izel\nlet x = 1 < 2\n```\n# Subheading\n- trailing".to_string(),
            ))],
            span: Span::dummy(),
        };
        let other_attr = ast::Attribute {
            name: "inline".to_string(),
            args: vec![],
            span: Span::dummy(),
        };
        let f = ast::Forge {
            name: "compute".to_string(),
            name_span: Span::dummy(),
            visibility: ast::Visibility::Open,
            is_flow: false,
            generic_params: vec![],
            params: vec![],
            ret_type: ast::Type::Prim("i32".to_string()),
            effects: vec![],
            attributes: vec![doc_attr.clone(), other_attr],
            requires: vec![],
            ensures: vec![],
            body: None,
            span: Span::dummy(),
        };
        let s = ast::Shape {
            name: "Vec2".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            fields: vec![],
            attributes: vec![doc_attr],
            invariants: vec![],
            span: Span::dummy(),
        };
        let module = ast::Module {
            items: vec![
                ast::Item::Forge(f.clone()),
                ast::Item::Shape(s),
                ast::Item::Dual(ast::Dual {
                    name: "MyDual".to_string(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    items: vec![ast::Item::Forge(f.clone())],
                    attributes: vec![],
                    span: Span::dummy(),
                }),
                ast::Item::Ward(ast::Ward {
                    name: "MyWard".to_string(),
                    visibility: ast::Visibility::Open,
                    items: vec![ast::Item::Forge(f)],
                    attributes: vec![],
                    span: Span::dummy(),
                }),
            ],
        };
        let mut gen = DocGenerator::default();
        let html = gen.generate_html("Test <Doc> & \"API\"", &module);
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Test &lt;Doc&gt; &amp; &quot;API&quot;"));
        assert!(html.contains("compute"));
        assert!(html.contains("Vec2"));
        assert!(html.contains("MyDual"));
        assert!(html.contains("MyWard"));
        assert!(html.contains("<ul>"));
        assert!(html.contains("<pre><code class=\"language-iz\">"));
        let plain_html = DocGenerator::render_markdown_html("plain", "```\nhello\n```\n");
        assert!(plain_html.contains("<pre><code>hello"));
    }

    #[test]
    fn test_v0291_markdown_to_html_all_list_and_unclosed_code_transitions() {
        let md = "- item1
# H1
- item2
## H2
- item3
plain para
- item4";
        let html = DocGenerator::render_markdown_html("T", md);
        assert!(html.contains(
            "</ul>
<h1>H1</h1>"
        ));
        assert!(html.contains(
            "</ul>
<h2>H2</h2>"
        ));
        assert!(html.contains(
            "</ul>
<p>plain para</p>"
        ));
        assert!(html.contains(
            "<li>item4</li>
</ul>"
        ));

        let unclosed_code = "```izel
forge main() {}";
        let html2 = DocGenerator::render_markdown_html("C", unclosed_code);
        assert!(html2.contains("</code></pre>"));
    }

    #[test]
    fn doc_extracts_attrs_across_scroll_weave_alias_dual_ward() {
        let doc_attr = |msg: &str| ast::Attribute {
            name: "doc".into(),
            args: vec![ast::Expr::Literal(ast::Literal::Str(msg.into()))],
            span: Span::dummy(),
        };
        let module = ast::Module {
            items: vec![
                ast::Item::Scroll(ast::Scroll {
                    name: "Color".into(),
                    visibility: ast::Visibility::Open,
                    variants: vec![ast::Variant {
                        name: "Red".into(),
                        fields: None,
                        span: Span::dummy(),
                    }],
                    attributes: vec![doc_attr("Scroll doc")],
                    span: Span::dummy(),
                }),
                ast::Item::Weave(ast::Weave {
                    name: "Printable".into(),
                    visibility: ast::Visibility::Open,
                    parents: vec![],
                    associated_types: vec![],
                    methods: vec![],
                    attributes: vec![doc_attr("Weave doc")],
                    span: Span::dummy(),
                }),
                ast::Item::Alias(ast::Alias {
                    name: "Num".into(),
                    visibility: ast::Visibility::Open,
                    ty: ast::Type::Prim("i32".into()),
                    attributes: vec![doc_attr("Alias doc")],
                    span: Span::dummy(),
                }),
                ast::Item::Dual(ast::Dual {
                    name: "Mirror".into(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![],
                    items: vec![],
                    attributes: vec![doc_attr("Dual doc")],
                    span: Span::dummy(),
                }),
                ast::Item::Ward(ast::Ward {
                    name: "Guarded".into(),
                    visibility: ast::Visibility::Open,
                    items: vec![],
                    attributes: vec![doc_attr("Ward doc")],
                    span: Span::dummy(),
                }),
            ],
        };
        let md = DocGenerator::new().generate(&module);
        for expected in [
            "Scroll doc",
            "Weave doc",
            "Alias doc",
            "Dual doc",
            "Ward doc",
        ] {
            assert!(md.contains(expected), "missing {expected} in:\n{md}");
        }
    }

    #[test]
    fn test_v0520_format_type_preserves_generics_and_witness() {
        let path_ty = ast::Type::Path(
            vec!["std".into(), "Map".into()],
            vec![
                ast::GenericArg::Type(ast::Type::Prim("str".into())),
                ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Int(4))),
            ],
        );
        assert_eq!(format_type(&path_ty), "std::Map<str, 4>");
        let wit_ty = ast::Type::Witness(Box::new(ast::GenericArg::Type(ast::Type::Prim(
            "int".into(),
        ))));
        assert_eq!(format_type(&wit_ty), "Witness<int>");
    }

    #[test]
    fn test_v0560_format_const_binary_exprs() {
        let ops = [
            (ast::BinaryOp::Add, "+"),
            (ast::BinaryOp::Sub, "-"),
            (ast::BinaryOp::Mul, "*"),
            (ast::BinaryOp::Div, "/"),
            (ast::BinaryOp::Rem, "%"),
            (ast::BinaryOp::Eq, "=="),
            (ast::BinaryOp::Ne, "!="),
            (ast::BinaryOp::Lt, "<"),
            (ast::BinaryOp::Gt, ">"),
            (ast::BinaryOp::Le, "<="),
            (ast::BinaryOp::Ge, ">="),
            (ast::BinaryOp::And, "and"),
            (ast::BinaryOp::Or, "or"),
            (ast::BinaryOp::BitAnd, "&"),
            (ast::BinaryOp::BitOr, "|"),
            (ast::BinaryOp::BitXor, "^"),
            (ast::BinaryOp::Shl, "<<"),
            (ast::BinaryOp::Shr, ">>"),
            (ast::BinaryOp::Pipeline, "|>"),
        ];
        for (op, sym) in ops {
            let ty = ast::Type::Path(
                vec!["Buf".into()],
                vec![ast::GenericArg::Expr(ast::Expr::Binary(
                    op,
                    Box::new(ast::Expr::Ident("N".into(), izel_span::Span::dummy())),
                    Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                ))],
            );
            assert_eq!(format_type(&ty), format!("Buf<N {sym} 1>"));
        }
        let nested = ast::Type::Path(
            vec!["Buf".into()],
            vec![
                ast::GenericArg::Expr(ast::Expr::Binary(
                    ast::BinaryOp::Mul,
                    Box::new(ast::Expr::Binary(
                        ast::BinaryOp::Add,
                        Box::new(ast::Expr::Ident("N".into(), izel_span::Span::dummy())),
                        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                    )),
                    Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
                )),
                ast::GenericArg::Expr(ast::Expr::Binary(
                    ast::BinaryOp::Sub,
                    Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                    Box::new(ast::Expr::Binary(
                        ast::BinaryOp::Sub,
                        Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
                        Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
                    )),
                )),
                ast::GenericArg::Expr(ast::Expr::Binary(
                    ast::BinaryOp::Add,
                    Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                    Box::new(ast::Expr::Binary(
                        ast::BinaryOp::Mul,
                        Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
                        Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
                    )),
                )),
            ],
        );
        assert_eq!(
            format_type(&nested),
            "Buf<(N + 1) * 2, 1 - (2 - 3), 1 + 2 * 3>"
        );
    }

    #[test]
    fn test_v0580_format_nested_same_kind_unary() {
        let neg_neg = ast::Expr::Unary(
            ast::UnaryOp::Neg,
            Box::new(ast::Expr::Unary(
                ast::UnaryOp::Neg,
                Box::new(ast::Expr::Ident("x".to_string(), izel_span::Span::dummy())),
            )),
        );
        assert_eq!(format_const_expr(&neg_neg), "-(-x)");
        let not_neg = ast::Expr::Unary(
            ast::UnaryOp::Not,
            Box::new(ast::Expr::Unary(
                ast::UnaryOp::Neg,
                Box::new(ast::Expr::Ident("x".to_string(), izel_span::Span::dummy())),
            )),
        );
        assert_eq!(format_const_expr(&not_neg), "not -x");
    }

    #[test]
    fn test_v0650_format_const_expr_cast() {
        let cast = ast::Expr::Cast(
            Box::new(ast::Expr::Literal(ast::Literal::Int(42))),
            ast::Type::Prim("u64".to_string()),
        );
        assert_eq!(super::format_const_expr(&cast), "42 as u64");
        let neg_cast = ast::Expr::Unary(ast::UnaryOp::Neg, Box::new(cast.clone()));
        assert_eq!(super::format_const_expr(&neg_cast), "-(42 as u64)");
        assert_eq!(super::format_const_expr_prec(&cast, 10, true), "42 as u64");
        assert_eq!(
            super::format_const_expr_prec(&cast, 13, false),
            "(42 as u64)"
        );
    }

    #[test]
    fn test_v0650_cast_rhs_add_prec() {
        let cast_expr = || {
            ast::Expr::Cast(
                Box::new(ast::Expr::Ident("x".to_string(), izel_span::Span::dummy())),
                ast::Type::Path(vec!["i64".to_string()], vec![]),
            )
        };
        let add_rhs = ast::Expr::Binary(
            ast::BinaryOp::Add,
            Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            Box::new(cast_expr()),
        );
        let mul_rhs = ast::Expr::Binary(
            ast::BinaryOp::Mul,
            Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
            Box::new(cast_expr()),
        );
        let ty_add = ast::Type::Path(
            vec!["Arr".to_string()],
            vec![ast::GenericArg::Expr(add_rhs)],
        );
        let ty_mul = ast::Type::Path(
            vec!["Arr".to_string()],
            vec![ast::GenericArg::Expr(mul_rhs)],
        );
        assert_eq!(format_type(&ty_add), "Arr<1 + x as i64>");
        assert_eq!(format_type(&ty_mul), "Arr<2 * x as i64>");

        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(1),
            izel_span::SourceId(0),
        );
        let eq_in_lt = ast::Expr::Binary(
            ast::BinaryOp::Lt,
            Box::new(ast::Expr::Binary(
                ast::BinaryOp::Eq,
                Box::new(ast::Expr::Ident("a".into(), sp)),
                Box::new(ast::Expr::Ident("b".into(), sp)),
            )),
            Box::new(ast::Expr::Ident("c".into(), sp)),
        );
        assert_eq!(format_const_expr(&eq_in_lt), "(a == b) < c");
    }

    #[test]
    fn test_v0820_doc_renders_impl_blocks() {
        let sp = izel_span::Span::dummy();
        let module = ast::Module {
            items: vec![ast::Item::Impl(ast::Impl {
                target: ast::Type::Path(vec!["Point".to_string()], vec![]),
                weave: None,
                items: vec![ast::Item::Forge(ast::Forge {
                    name: "get_x".to_string(),
                    name_span: sp,
                    visibility: ast::Visibility::Open,
                    is_flow: false,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: ast::Type::Path(vec!["i64".to_string()], vec![]),
                    effects: vec![],
                    attributes: vec![ast::Attribute {
                        name: "doc".to_string(),
                        args: vec![ast::Expr::Literal(ast::Literal::Str(
                            "Returns x".to_string(),
                        ))],
                        span: sp,
                    }],
                    requires: vec![],
                    ensures: vec![],
                    body: None,
                    span: sp,
                })],
                attributes: vec![ast::Attribute {
                    name: "doc".to_string(),
                    args: vec![ast::Expr::Literal(ast::Literal::Str(
                        "Point methods".to_string(),
                    ))],
                    span: sp,
                }],
                span: sp,
            })],
        };
        let mut gen = DocGenerator::new();
        let md = gen.generate(&module);
        assert!(md.contains("## Impl: Point"), "md={}", md);
        assert!(md.contains("Point methods"), "md={}", md);
        assert!(md.contains("## Forge: get_x"), "md={}", md);
    }

    #[test]
    fn v0740_doc_renders_inline_code_h3_generics_scroll_payloads_and_contracts() {
        let sp = izel_span::Span::dummy();
        let module = ast::Module {
            items: vec![
                ast::Item::Forge(ast::Forge {
                    name: "id".to_string(),
                    name_span: sp,
                    visibility: ast::Visibility::Open,
                    is_flow: false,
                    generic_params: vec![
                        ast::GenericParam {
                            name: "T".to_string(),
                            bounds: vec!["Display".to_string()],
                            span: sp,
                        },
                        ast::GenericParam {
                            name: "U".to_string(),
                            bounds: vec![],
                            span: sp,
                        },
                    ],
                    params: vec![ast::Param {
                        name: "x".to_string(),
                        ty: ast::Type::Path(vec!["T".to_string()], vec![]),
                        default_value: None,
                        is_variadic: false,
                        span: sp,
                    }],
                    ret_type: ast::Type::Path(vec!["T".to_string()], vec![]),
                    effects: vec![],
                    attributes: vec![
                        ast::Attribute {
                            name: "doc".to_string(),
                            args: vec![ast::Expr::Literal(ast::Literal::Str(
                                "- item\n### Details\n### More `inline` and stray ` backtick"
                                    .to_string(),
                            ))],
                            span: sp,
                        },
                        ast::Attribute {
                            name: "doc".to_string(),
                            args: vec![ast::Expr::Literal(ast::Literal::Str(
                                "Uses `foo<T>` and unclosed `bar".to_string(),
                            ))],
                            span: sp,
                        },
                    ],
                    requires: vec![ast::Expr::Ident("x".to_string(), sp)],
                    ensures: vec![ast::Expr::Ident("x".to_string(), sp)],
                    body: None,
                    span: sp,
                }),
                ast::Item::Shape(ast::Shape {
                    name: "Boxed".to_string(),
                    visibility: ast::Visibility::Open,
                    generic_params: vec![ast::GenericParam {
                        name: "T".to_string(),
                        bounds: vec![],
                        span: sp,
                    }],
                    fields: vec![ast::Field {
                        name: "val".to_string(),
                        visibility: ast::Visibility::Open,
                        ty: ast::Type::Path(vec!["T".to_string()], vec![]),
                        span: sp,
                    }],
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
                                ty: ast::Type::Path(vec!["i64".to_string()], vec![]),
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
        let mut gen = DocGenerator::new();
        let html = gen.generate_html("Mod", &module);
        assert!(html.contains("<h3>Details</h3>"), "html: {html}");
        assert!(html.contains("<code>foo&lt;T&gt;</code>"), "html: {html}");
        assert!(html.contains("id&lt;T: Display, U&gt;"), "html: {html}");
        assert!(html.contains("Boxed&lt;T&gt;"), "html: {html}");
        assert!(html.contains("requires:"), "html: {html}");
        assert!(html.contains("ensures:"), "html: {html}");
        assert!(html.contains("Data(len: i64)"), "html: {html}");
    }

    #[test]
    fn test_v0830_doc_renders_weave_impl_header() {
        let sp = Span::dummy();
        let weave_file = ast::Module {
            items: vec![ast::Item::Impl(ast::Impl {
                attributes: vec![],
                weave: Some(ast::Type::Path(vec!["Display".to_string()], vec![])),
                target: ast::Type::Path(vec!["Point".to_string()], vec![]),
                items: vec![],
                span: sp,
            })],
        };
        let mut gen_weave = DocGenerator::new();
        let md_weave = gen_weave.generate(&weave_file);
        assert!(md_weave.contains("## Impl: Display for Point"));
    }

    #[test]
    fn test_v0840_doc_renders_static_bridge_and_bytestr() {
        let sp = Span::dummy();
        let file = ast::Module {
            items: vec![
                ast::Item::Static(ast::Static {
                    name: "LIMIT".to_string(),
                    visibility: ast::Visibility::Open,
                    ty: ast::Type::Prim("i64".to_string()),
                    value: Some(ast::Expr::Literal(ast::Literal::ByteStr(b"ok".to_vec()))),
                    is_mut: false,
                    attributes: vec![ast::Attribute {
                        name: "doc".to_string(),
                        args: vec![ast::Expr::Literal(ast::Literal::Str(
                            "Max limit".to_string(),
                        ))],
                        span: sp,
                    }],
                    span: sp,
                }),
                ast::Item::Static(ast::Static {
                    name: "COUNTER".to_string(),
                    visibility: ast::Visibility::Open,
                    ty: ast::Type::Prim("i64".to_string()),
                    value: None,
                    is_mut: true,
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Bridge(ast::Bridge {
                    abi: Some("C".to_string()),
                    items: vec![ast::Item::Forge(ast::Forge {
                        name: "puts".to_string(),
                        name_span: sp,
                        visibility: ast::Visibility::Open,
                        is_flow: false,
                        generic_params: vec![],
                        params: vec![],
                        ret_type: ast::Type::Prim("i32".to_string()),
                        effects: vec![],
                        requires: vec![],
                        ensures: vec![],
                        body: None,
                        attributes: vec![],
                        span: sp,
                    })],
                    attributes: vec![],
                    span: sp,
                }),
                ast::Item::Bridge(ast::Bridge {
                    abi: None,
                    items: vec![],
                    attributes: vec![],
                    span: sp,
                }),
            ],
        };
        let mut gen = DocGenerator::new();
        let md = gen.generate(&file);
        assert!(md.contains("## Static: LIMIT: i64"));
        assert!(md.contains("Max limit"));
        assert!(md.contains("## Static: ~COUNTER: i64"));
        assert!(md.contains("## Bridge (C)"));
        assert!(md.contains("puts"));
        assert!(md.contains("## Bridge\n"));
        assert_eq!(
            format_const_expr(&ast::Expr::Literal(ast::Literal::ByteStr(vec![
                0x80, 0xff, b'h', b'i', b'\\', b'"', b'\n', b'\r', b'\t',
            ]))),
            "b\"\\x80\\xffhi\\\\\\\"\\n\\r\\t\""
        );
    }

    #[test]
    fn test_v0910_nested_items_use_h3_headings() {
        let sp = Span::dummy();
        let module = ast::Module {
            items: vec![ast::Item::Ward(ast::Ward {
                name: "math".to_string(),
                visibility: ast::Visibility::Open,
                items: vec![ast::Item::Forge(ast::Forge {
                    name: "add".to_string(),
                    name_span: sp,
                    visibility: ast::Visibility::Open,
                    is_flow: false,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: ast::Type::Prim("i32".to_string()),
                    effects: vec![],
                    requires: vec![],
                    ensures: vec![],
                    body: None,
                    attributes: vec![],
                    span: sp,
                })],
                attributes: vec![],
                span: sp,
            })],
        };
        let mut gen = DocGenerator::new();
        let md = gen.generate(&module);
        assert!(md.contains("## Ward: math"), "{md}");
        assert!(md.contains("### Forge: add"), "{md}");
    }

    #[test]
    fn test_v0920_doc_h4_to_h6_html_and_heading_level_reset() {
        let html = DocGenerator::render_markdown_html(
            "Deep",
            "# H1\n## H2\n### H3\n#### H4\n##### H5\n###### H6\n##NoSpace\n####### Seven\n- item\n#### AfterList\n",
        );
        assert!(html.contains("<h4>H4</h4>"), "html={html}");
        assert!(html.contains("<h5>H5</h5>"), "html={html}");
        assert!(html.contains("<h6>H6</h6>"), "html={html}");
        assert!(html.contains("</ul>\n<h4>AfterList</h4>"), "html={html}");
        let mut gen = DocGenerator::new();
        gen.heading_level = 5;
        let empty = ast::Module { items: vec![] };
        let _ = gen.generate(&empty);
        assert_eq!(gen.heading_level, 2);
    }
    #[test]
    fn test_v0930_doc_renders_echo_macro_and_draw() {
        let sp = Span::dummy();
        let module = ast::Module {
            items: vec![
                ast::Item::Echo(ast::Echo {
                    body: ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: sp,
                    },
                    attributes: vec![ast::Attribute {
                        name: "doc".into(),
                        args: vec![ast::Expr::Literal(ast::Literal::Str("Echo doc".into()))],
                        span: sp,
                    }],
                    span: sp,
                }),
                ast::Item::Macro(ast::MacroDecl {
                    attributes: vec![ast::Attribute {
                        name: "doc".into(),
                        args: vec![ast::Expr::Literal(ast::Literal::Str("Macro doc".into()))],
                        span: sp,
                    }],
                    name: "my_macro".into(),
                    params: vec![
                        ast::MacroParam {
                            name: "a".into(),
                            is_variadic: false,
                            span: sp,
                        },
                        ast::MacroParam {
                            name: "rest".into(),
                            is_variadic: true,
                            span: sp,
                        },
                    ],
                    body: ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: sp,
                    },
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".into(), "json".into()],
                    is_wildcard: false,
                    span: sp,
                }),
                ast::Item::Draw(ast::Draw {
                    path: vec!["std".into(), "math".into()],
                    is_wildcard: true,
                    span: sp,
                }),
            ],
        };
        let mut gen = DocGenerator::new();
        let md = gen.generate(&module);
        assert!(md.contains("Echo Block"));
        assert!(md.contains("Echo doc"));
        assert!(md.contains("Macro `my_macro`(a, rest...)"));
        assert!(md.contains("Macro doc"));
        assert!(md.contains("Import `std/json`"));
        assert!(md.contains("Import `std/math/*`"));
    }

    #[test]
    fn test_v01060_format_const_expr_path_and_arrays() {
        let p_plain = ast::Expr::Path(vec!["limits".into(), "MAX".into()], vec![]);
        assert_eq!(format_const_expr(&p_plain), "limits::MAX");
        let p_gen = ast::Expr::Path(
            vec!["Box".into(), "SIZE".into()],
            vec![ast::GenericArg::Type(ast::Type::Prim("int".into()))],
        );
        assert_eq!(format_const_expr(&p_gen), "Box::SIZE::<int>");
        let arr = ast::Expr::Array(vec![
            ast::Expr::Literal(ast::Literal::Int(1)),
            ast::Expr::Literal(ast::Literal::Int(2)),
        ]);
        assert_eq!(format_const_expr(&arr), "[1, 2]");
        let rep = ast::Expr::ArrayRepeat(
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
            Box::new(ast::Expr::Literal(ast::Literal::Int(4))),
        );
        assert_eq!(format_const_expr(&rep), "[0; 4]");
    }

    #[test]
    fn test_v01070_format_const_expr_call_member_index_struct() {
        use izel_span::{BytePos, SourceId};
        let sp = Span::new(BytePos(0), BytePos(1), SourceId(0));
        let call = ast::Expr::Call(
            Box::new(ast::Expr::Path(vec!["Color".into(), "rgb".into()], vec![])),
            vec![
                ast::Arg {
                    label: None,
                    value: ast::Expr::Literal(ast::Literal::Int(255)),
                    span: sp,
                },
                ast::Arg {
                    label: Some("alpha".into()),
                    value: ast::Expr::Literal(ast::Literal::Int(1)),
                    span: sp,
                },
            ],
        );
        assert_eq!(format_const_expr(&call), "Color::rgb(255, alpha: 1)");

        let member = ast::Expr::Member(
            Box::new(ast::Expr::Ident("cfg".into(), sp)),
            "limit".into(),
            sp,
        );
        assert_eq!(format_const_expr(&member), "cfg.limit");

        let index = ast::Expr::Index(
            Box::new(ast::Expr::Ident("TABLE".into(), sp)),
            Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
        );
        assert_eq!(format_const_expr(&index), "TABLE[0]");

        let empty_struct = ast::Expr::StructLiteral {
            path: ast::Type::Path(vec!["Unit".into()], vec![]),
            fields: vec![],
        };
        assert_eq!(format_const_expr(&empty_struct), "Unit {}");

        let point = ast::Expr::StructLiteral {
            path: ast::Type::Path(vec!["Point".into()], vec![]),
            fields: vec![
                ("x".into(), ast::Expr::Literal(ast::Literal::Int(1))),
                ("y".into(), ast::Expr::Literal(ast::Literal::Int(2))),
            ],
        };
        assert_eq!(format_const_expr(&point), "Point { x: 1, y: 2 }");
    }

    #[test]
    fn test_v01080_const_expr_and_item_metadata_rendering() {
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(0),
            izel_span::SourceId(0),
        );
        let wit = ast::Expr::WitnessNew(Box::new(ast::GenericArg::Type(ast::Type::Path(
            vec!["Positive".into()],
            vec![],
        ))));
        assert_eq!(format_const_expr(&wit), "Witness::<Positive>::new()");
        let raw_e = ast::Expr::Raw(Box::new(ast::Expr::Ident("p".into(), sp)));
        assert_eq!(format_const_expr(&raw_e), "raw p");
        let tide_e = ast::Expr::Tide(Box::new(ast::Expr::Ident("fut".into(), sp)));
        assert_eq!(format_const_expr(&tide_e), "tide fut");
        let casc_plain = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Ident("res".into(), sp)),
            context: None,
        };
        assert_eq!(format_const_expr(&casc_plain), "res?");
        let casc_ctx = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Ident("res".into(), sp)),
            context: Some(Box::new(ast::Expr::Literal(ast::Literal::Str(
                "oops".into(),
            )))),
        };
        assert_eq!(format_const_expr(&casc_ctx), "res? : \"oops\"");
        let given_plain = ast::Expr::Given {
            cond: Box::new(ast::Expr::Ident("ok".into(), sp)),
            then_block: ast::Block {
                stmts: vec![],
                expr: None,
                span: sp,
            },
            else_expr: None,
        };
        assert_eq!(format_const_expr(&given_plain), "given ok { ... }");
        let given_else = ast::Expr::Given {
            cond: Box::new(ast::Expr::Ident("ok".into(), sp)),
            then_block: ast::Block {
                stmts: vec![],
                expr: None,
                span: sp,
            },
            else_expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(0)))),
        };
        assert_eq!(format_const_expr(&given_else), "given ok { ... } else 0");
        assert_eq!(DocGenerator::escape_html("a'b"), "a&#39;b");
    }

    #[test]
    fn test_v01090_doc_dual_generics_and_const_expr_parens() {
        let dual_item = ast::Item::Dual(ast::Dual {
            name: "Pair".into(),
            generic_params: vec![ast::GenericParam {
                name: "T".into(),
                bounds: vec![],
                span: Span::dummy(),
            }],
            items: vec![],
            visibility: ast::Visibility::Open,
            attributes: vec![],
            span: Span::dummy(),
        });
        let module = ast::Module {
            items: vec![dual_item],
        };
        let mut gen = DocGenerator::new();
        let out = gen.generate(&module);
        assert!(out.contains("Dual: Pair<T>"), "{out}");

        let raw_e = ast::Expr::Raw(Box::new(ast::Expr::Literal(ast::Literal::Int(1))));
        let tide_e = ast::Expr::Tide(Box::new(ast::Expr::Literal(ast::Literal::Int(2))));
        let casc_e = ast::Expr::Cascade {
            expr: Box::new(ast::Expr::Ident("f".into(), Span::dummy())),
            context: None,
        };
        let given_e = ast::Expr::Given {
            cond: Box::new(ast::Expr::Ident("ok".into(), Span::dummy())),
            then_block: ast::Block {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            },
            else_expr: None,
        };
        assert_eq!(format_const_expr_prec(&raw_e, 13, false), "(raw 1)");
        assert_eq!(format_const_expr_prec(&tide_e, 13, false), "(tide 2)");
        assert_eq!(format_const_expr_prec(&casc_e, 13, false), "(f?)");
        assert_eq!(
            format_const_expr_prec(&given_e, 1, false),
            "(given ok { ... })"
        );
        assert_eq!(format_const_expr_prec(&raw_e, 0, false), "raw 1");
        assert_eq!(format_const_expr_prec(&tide_e, 0, false), "tide 2");
        assert_eq!(format_const_expr_prec(&casc_e, 0, false), "f?");
        assert_eq!(
            format_const_expr_prec(&given_e, 0, false),
            "given ok { ... }"
        );
    }

    #[test]
    fn test_v01120_nested_code_fence_matching() {
        let html = DocGenerator::render_markdown_html(
            "Fence",
            "````md\n```izel\n````still-inside\nforge a() {}\n```\n````\n",
        );
        assert!(html.contains("language-md"));
        assert!(html.contains("```izel"));
        assert!(html.contains("forge a() {}"));
    }
}
