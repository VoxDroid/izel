use izel_span::Span;
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Visibility {
    Open,
    Hidden,
    Pkg,
    PkgPath(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Module {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Attribute {
    pub name: String,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Item {
    Forge(Forge),
    Shape(Shape),
    Scroll(Scroll),
    Weave(Weave),
    Dual(Dual),
    Impl(Impl),
    Alias(Alias),
    Ward(Ward),
    Draw(Draw),
    Macro(MacroDecl),
    Static(Static),
    Echo(Echo),
    Bridge(Bridge),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Forge {
    pub name: String,
    pub name_span: Span,
    pub visibility: Visibility,
    pub is_flow: bool,
    pub generic_params: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub ret_type: Type,
    pub effects: Vec<String>,
    pub attributes: Vec<Attribute>,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub body: Option<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GenericParam {
    pub name: String,
    pub bounds: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Param {
    pub name: String,
    pub ty: Type,
    pub default_value: Option<Expr>,
    pub is_variadic: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Dual {
    pub name: String,
    pub visibility: Visibility,
    pub generic_params: Vec<GenericParam>,
    pub items: Vec<Item>,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shape {
    pub name: String,
    pub visibility: Visibility,
    pub generic_params: Vec<GenericParam>,
    pub fields: Vec<Field>,
    pub attributes: Vec<Attribute>,
    pub invariants: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Field {
    pub name: String,
    pub visibility: Visibility,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Scroll {
    pub name: String,
    pub visibility: Visibility,
    pub variants: Vec<Variant>,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Variant {
    pub name: String,
    pub fields: Option<Vec<Field>>, // for data-carrying variants
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Weave {
    pub name: String,
    pub visibility: Visibility,
    pub parents: Vec<Type>,
    pub associated_types: Vec<String>,
    pub methods: Vec<Forge>,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Impl {
    pub target: Type,
    pub weave: Option<Type>,
    pub items: Vec<Item>,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Alias {
    pub name: String,
    pub visibility: Visibility,
    pub ty: Type,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ward {
    pub name: String,
    pub visibility: Visibility,
    pub items: Vec<Item>,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Draw {
    pub path: Vec<String>,
    pub is_wildcard: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MacroDecl {
    pub name: String,
    pub params: Vec<MacroParam>,
    pub body: Block,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MacroParam {
    pub name: String,
    pub is_variadic: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Static {
    pub name: String,
    pub visibility: Visibility,
    pub ty: Type,
    pub value: Option<Expr>,
    pub is_mut: bool,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Echo {
    pub body: Block,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bridge {
    pub abi: Option<String>,
    pub items: Vec<Item>,
    pub attributes: Vec<Attribute>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Expr {
    Literal(Literal),
    Ident(String, Span),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Call(Box<Expr>, Vec<Arg>),
    Member(Box<Expr>, String, Span),
    Index(Box<Expr>, Box<Expr>),
    Path(Vec<String>, Vec<GenericArg>), // For turbofish/qualified paths
    Block(Block),
    Given {
        cond: Box<Expr>,
        then_block: Block,
        else_expr: Option<Box<Expr>>,
    },
    Branch {
        target: Box<Expr>,
        arms: Vec<Arm>,
    },
    Loop(Block),
    While {
        cond: Box<Expr>,
        body: Block,
    },
    Each {
        var: String,
        iter: Box<Expr>,
        body: Block,
    },
    Raw(Box<Expr>),
    Bind {
        params: Vec<String>,
        body: Box<Expr>,
    },
    StructLiteral {
        path: Type,
        fields: Vec<(String, Expr)>,
    },
    Return(Box<Expr>),
    Next,
    Break,
    Zone {
        name: String,
        body: Block,
    },
    Cascade {
        expr: Box<Expr>,
        context: Option<Box<Expr>>,
    },
    Seek {
        body: Block,
        catch_var: Option<String>,
        catch_body: Option<Block>,
    },
    Tide(Box<Expr>),
    Cast(Box<Expr>, Type),
    WitnessNew(Box<GenericArg>),
    Array(Vec<Expr>),
    ArrayRepeat(Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Arg {
    pub label: Option<String>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Literal {
    Int(i128),
    Float(f64),
    Str(String),
    ByteStr(Vec<u8>),
    Bool(bool),
    Nil,
}

impl PartialEq for Literal {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Literal::Int(a), Literal::Int(b)) => a == b,
            (Literal::Float(a), Literal::Float(b)) => a.to_bits() == b.to_bits(),
            (Literal::Str(a), Literal::Str(b)) => a == b,
            (Literal::ByteStr(a), Literal::ByteStr(b)) => a == b,
            (Literal::Bool(a), Literal::Bool(b)) => a == b,
            (Literal::Nil, Literal::Nil) => true,
            _ => false,
        }
    }
}

impl Eq for Literal {}

impl Hash for Literal {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Literal::Int(v) => v.hash(state),
            Literal::Float(v) => v.to_bits().hash(state),
            Literal::Str(v) => v.hash(state),
            Literal::ByteStr(v) => v.hash(state),
            Literal::Bool(v) => v.hash(state),
            Literal::Nil => 0.hash(state),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Pipeline,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Neg,
    Not,
    BitNot,
    Deref,
    Ref(bool), // bool is mut
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub expr: Option<Box<Expr>>, // Trailing expression
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Stmt {
    Expr(Expr),
    Let {
        pat: Pattern,
        ty: Option<Type>,
        init: Option<Expr>,
        span: Span,
    },
    Assign {
        target: Expr,
        expr: Expr,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GenericArg {
    Type(Type),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Prim(String),
    Path(Vec<String>, Vec<GenericArg>),
    Optional(Box<Type>),
    Cascade(Box<Type>),
    Pointer(Box<Type>, bool), // bool is mut
    Slice(Box<Type>),
    Witness(Box<GenericArg>),
    SelfType,
    Error,
    Function {
        params: Vec<Type>,
        ret: Box<Type>,
        effects: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Arm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pattern {
    Ident(String, bool, izel_span::Span), // name, is_mut, span
    Variant(String, Vec<Pattern>),
    Literal(Literal),
    Struct {
        path: Type,
        fields: Vec<(String, Pattern)>,
    },
    Tuple(Vec<Pattern>),
    Slice(Vec<Pattern>),
    Rest(String),     // e.g. ...tail
    Or(Vec<Pattern>), // e.g. A | B
    Wildcard,
}

pub trait AlphaEq {
    fn alpha_eq(&self, other: &Self) -> bool;
}

impl AlphaEq for Expr {
    fn alpha_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Expr::Literal(a), Expr::Literal(b)) => a == b,
            (Expr::Ident(a, _), Expr::Ident(b, _)) => a == b,
            (Expr::Binary(op1, l1, r1), Expr::Binary(op2, l2, r2)) => {
                op1 == op2 && l1.alpha_eq(l2) && r1.alpha_eq(r2)
            }
            (Expr::Unary(op1, e1), Expr::Unary(op2, e2)) => op1 == op2 && e1.alpha_eq(e2),
            (Expr::Call(c1, a1), Expr::Call(c2, a2)) => {
                c1.alpha_eq(c2)
                    && a1.len() == a2.len()
                    && a1.iter().zip(a2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Expr::Member(o1, f1, _), Expr::Member(o2, f2, _)) => o1.alpha_eq(o2) && f1 == f2,
            (Expr::Index(b1, i1), Expr::Index(b2, i2)) => b1.alpha_eq(b2) && i1.alpha_eq(i2),
            (Expr::Path(p1, g1), Expr::Path(p2, g2)) => {
                p1 == p2
                    && g1.len() == g2.len()
                    && g1.iter().zip(g2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Expr::Block(b1), Expr::Block(b2)) => b1.alpha_eq(b2),
            (
                Expr::Given {
                    cond: c1,
                    then_block: t1,
                    else_expr: e1,
                },
                Expr::Given {
                    cond: c2,
                    then_block: t2,
                    else_expr: e2,
                },
            ) => {
                c1.alpha_eq(c2)
                    && t1.alpha_eq(t2)
                    && match (e1, e2) {
                        (Some(x), Some(y)) => x.alpha_eq(y),
                        (None, None) => true,
                        _ => false,
                    }
            }
            (
                Expr::Branch {
                    target: t1,
                    arms: a1,
                },
                Expr::Branch {
                    target: t2,
                    arms: a2,
                },
            ) => {
                t1.alpha_eq(t2)
                    && a1.len() == a2.len()
                    && a1.iter().zip(a2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Expr::Loop(b1), Expr::Loop(b2)) => b1.alpha_eq(b2),
            (Expr::While { cond: c1, body: b1 }, Expr::While { cond: c2, body: b2 }) => {
                c1.alpha_eq(c2) && b1.alpha_eq(b2)
            }
            (
                Expr::Each {
                    var: v1,
                    iter: i1,
                    body: b1,
                },
                Expr::Each {
                    var: v2,
                    iter: i2,
                    body: b2,
                },
            ) => v1 == v2 && i1.alpha_eq(i2) && b1.alpha_eq(b2),
            (Expr::Raw(e1), Expr::Raw(e2)) => e1.alpha_eq(e2),
            (
                Expr::Bind {
                    params: p1,
                    body: b1,
                },
                Expr::Bind {
                    params: p2,
                    body: b2,
                },
            ) => p1 == p2 && b1.alpha_eq(b2),
            (
                Expr::StructLiteral {
                    path: p1,
                    fields: f1,
                },
                Expr::StructLiteral {
                    path: p2,
                    fields: f2,
                },
            ) => {
                p1.alpha_eq(p2)
                    && f1.len() == f2.len()
                    && f1
                        .iter()
                        .zip(f2.iter())
                        .all(|((n1, e1), (n2, e2))| n1 == n2 && e1.alpha_eq(e2))
            }
            (Expr::Return(e1), Expr::Return(e2)) => e1.alpha_eq(e2),
            (Expr::Next, Expr::Next) => true,
            (Expr::Break, Expr::Break) => true,
            (Expr::Zone { name: n1, body: b1 }, Expr::Zone { name: n2, body: b2 }) => {
                n1 == n2 && b1.alpha_eq(b2)
            }
            (
                Expr::Cascade {
                    expr: e1,
                    context: c1,
                },
                Expr::Cascade {
                    expr: e2,
                    context: c2,
                },
            ) => {
                e1.alpha_eq(e2)
                    && match (c1, c2) {
                        (Some(x), Some(y)) => x.alpha_eq(y),
                        (None, None) => true,
                        _ => false,
                    }
            }
            (
                Expr::Seek {
                    body: b1,
                    catch_var: v1,
                    catch_body: cb1,
                },
                Expr::Seek {
                    body: b2,
                    catch_var: v2,
                    catch_body: cb2,
                },
            ) => {
                b1.alpha_eq(b2)
                    && v1 == v2
                    && match (cb1, cb2) {
                        (Some(x), Some(y)) => x.alpha_eq(y),
                        (None, None) => true,
                        _ => false,
                    }
            }
            (Expr::Tide(e1), Expr::Tide(e2)) => e1.alpha_eq(e2),
            (Expr::Cast(e1, t1), Expr::Cast(e2, t2)) => e1.alpha_eq(e2) && t1 == t2,
            (Expr::WitnessNew(a1), Expr::WitnessNew(a2)) => a1.alpha_eq(a2),
            (Expr::Array(a1), Expr::Array(a2)) => {
                a1.len() == a2.len() && a1.iter().zip(a2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Expr::ArrayRepeat(v1, c1), Expr::ArrayRepeat(v2, c2)) => {
                v1.alpha_eq(v2) && c1.alpha_eq(c2)
            }
            _ => false,
        }
    }
}

impl AlphaEq for Arg {
    fn alpha_eq(&self, other: &Self) -> bool {
        self.label == other.label && self.value.alpha_eq(&other.value)
    }
}

impl AlphaEq for Block {
    fn alpha_eq(&self, other: &Self) -> bool {
        self.stmts.len() == other.stmts.len()
            && self
                .stmts
                .iter()
                .zip(other.stmts.iter())
                .all(|(a, b)| a.alpha_eq(b))
            && match (&self.expr, &other.expr) {
                (Some(e1), Some(e2)) => e1.alpha_eq(e2),
                (None, None) => true,
                _ => false,
            }
    }
}

impl AlphaEq for Stmt {
    fn alpha_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Stmt::Expr(e1), Stmt::Expr(e2)) => e1.alpha_eq(e2),
            (
                Stmt::Let {
                    pat: p1,
                    ty: t1,
                    init: i1,
                    ..
                },
                Stmt::Let {
                    pat: p2,
                    ty: t2,
                    init: i2,
                    ..
                },
            ) => {
                p1.alpha_eq(p2)
                    && match (t1, t2) {
                        (Some(x), Some(y)) => x.alpha_eq(y),
                        (None, None) => true,
                        _ => false,
                    }
                    && match (i1, i2) {
                        (Some(x), Some(y)) => x.alpha_eq(y),
                        (None, None) => true,
                        _ => false,
                    }
            }
            (
                Stmt::Assign {
                    target: t1,
                    expr: e1,
                    ..
                },
                Stmt::Assign {
                    target: t2,
                    expr: e2,
                    ..
                },
            ) => t1.alpha_eq(t2) && e1.alpha_eq(e2),
            _ => false,
        }
    }
}

impl AlphaEq for Pattern {
    fn alpha_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Pattern::Ident(n1, m1, _), Pattern::Ident(n2, m2, _)) => n1 == n2 && m1 == m2,
            (Pattern::Variant(n1, p1), Pattern::Variant(n2, p2)) => {
                n1 == n2
                    && p1.len() == p2.len()
                    && p1.iter().zip(p2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Pattern::Literal(l1), Pattern::Literal(l2)) => l1 == l2,
            (
                Pattern::Struct {
                    path: p1,
                    fields: f1,
                },
                Pattern::Struct {
                    path: p2,
                    fields: f2,
                },
            ) => {
                p1.alpha_eq(p2)
                    && f1.len() == f2.len()
                    && f1
                        .iter()
                        .zip(f2.iter())
                        .all(|((n1, p1), (n2, p2))| n1 == n2 && p1.alpha_eq(p2))
            }
            (Pattern::Tuple(p1), Pattern::Tuple(p2)) => {
                p1.len() == p2.len() && p1.iter().zip(p2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Pattern::Slice(p1), Pattern::Slice(p2)) => {
                p1.len() == p2.len() && p1.iter().zip(p2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Pattern::Rest(n1), Pattern::Rest(n2)) => n1 == n2,
            (Pattern::Or(p1), Pattern::Or(p2)) => {
                p1.len() == p2.len() && p1.iter().zip(p2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Pattern::Wildcard, Pattern::Wildcard) => true,
            _ => false,
        }
    }
}

impl AlphaEq for Type {
    fn alpha_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Type::Prim(p1), Type::Prim(p2)) => p1 == p2,
            (Type::Path(p1, g1), Type::Path(p2, g2)) => {
                p1 == p2
                    && g1.len() == g2.len()
                    && g1.iter().zip(g2.iter()).all(|(x, y)| x.alpha_eq(y))
            }
            (Type::Optional(t1), Type::Optional(t2)) => t1.alpha_eq(t2),
            (Type::Cascade(t1), Type::Cascade(t2)) => t1.alpha_eq(t2),
            (Type::Pointer(t1, m1), Type::Pointer(t2, m2)) => m1 == m2 && t1.alpha_eq(t2),
            (Type::Slice(t1), Type::Slice(t2)) => t1.alpha_eq(t2),
            (Type::Witness(a1), Type::Witness(a2)) => a1.alpha_eq(a2),
            (Type::SelfType, Type::SelfType) => true,
            (Type::Error, Type::Error) => true,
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
                p1.len() == p2.len()
                    && p1.iter().zip(p2.iter()).all(|(x, y)| x.alpha_eq(y))
                    && r1.alpha_eq(r2)
                    && e1 == e2
            }
            _ => false,
        }
    }
}

impl AlphaEq for GenericArg {
    fn alpha_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (GenericArg::Type(t1), GenericArg::Type(t2)) => t1.alpha_eq(t2),
            (GenericArg::Expr(e1), GenericArg::Expr(e2)) => e1.alpha_eq(e2),
            _ => false,
        }
    }
}

impl AlphaEq for Arm {
    fn alpha_eq(&self, other: &Self) -> bool {
        self.pattern.alpha_eq(&other.pattern)
            && match (&self.guard, &other.guard) {
                (Some(g1), Some(g2)) => g1.alpha_eq(g2),
                (None, None) => true,
                _ => false,
            }
            && self.body.alpha_eq(&other.body)
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::Literal;

    #[test]
    fn literal_string_partial_eq_branch() {
        assert_eq!(
            Literal::Str("ok".to_string()),
            Literal::Str("ok".to_string())
        );
        assert_ne!(
            Literal::Str("ok".to_string()),
            Literal::Str("no".to_string())
        );
    }

    #[test]
    fn alpha_eq_covers_false_short_circuit_branches() {
        use super::*;
        use izel_span::Span;

        let sp = Span::dummy();
        let e1 = Expr::Literal(Literal::Int(1));
        let e2 = Expr::Literal(Literal::Int(2));
        let b1 = Block {
            stmts: vec![Stmt::Expr(e1.clone())],
            expr: None,
            span: sp,
        };
        let b2 = Block {
            stmts: vec![Stmt::Expr(e2.clone())],
            expr: None,
            span: sp,
        };
        let b_empty = Block {
            stmts: vec![],
            expr: None,
            span: sp,
        };
        let t1 = Type::Path(vec!["A".into()], vec![]);
        let t2 = Type::Path(vec!["B".into()], vec![]);
        let p1 = Pattern::Ident("x".into(), false, sp);
        let p2 = Pattern::Ident("y".into(), false, sp);
        let p1_mut = Pattern::Ident("x".into(), true, sp);

        // Expr::Binary
        assert!(
            !Expr::Binary(BinaryOp::Add, Box::new(e1.clone()), Box::new(e1.clone())).alpha_eq(
                &Expr::Binary(BinaryOp::Sub, Box::new(e1.clone()), Box::new(e1.clone()))
            )
        );
        assert!(
            !Expr::Binary(BinaryOp::Add, Box::new(e1.clone()), Box::new(e1.clone())).alpha_eq(
                &Expr::Binary(BinaryOp::Add, Box::new(e2.clone()), Box::new(e1.clone()))
            )
        );
        assert!(
            !Expr::Binary(BinaryOp::Add, Box::new(e1.clone()), Box::new(e1.clone())).alpha_eq(
                &Expr::Binary(BinaryOp::Add, Box::new(e1.clone()), Box::new(e2.clone()))
            )
        );
        // Expr::Unary
        assert!(!Expr::Unary(UnaryOp::Neg, Box::new(e1.clone()))
            .alpha_eq(&Expr::Unary(UnaryOp::Not, Box::new(e1.clone()))));
        assert!(!Expr::Unary(UnaryOp::Neg, Box::new(e1.clone()))
            .alpha_eq(&Expr::Unary(UnaryOp::Neg, Box::new(e2.clone()))));
        // Expr::Call & Arg
        let arg1 = Arg {
            label: Some("a".into()),
            value: e1.clone(),
            span: sp,
        };
        let arg2 = Arg {
            label: Some("b".into()),
            value: e1.clone(),
            span: sp,
        };
        let arg3 = Arg {
            label: Some("a".into()),
            value: e2.clone(),
            span: sp,
        };
        assert!(!arg1.alpha_eq(&arg2));
        assert!(!arg1.alpha_eq(&arg3));
        assert!(!Expr::Call(Box::new(e1.clone()), vec![arg1.clone()])
            .alpha_eq(&Expr::Call(Box::new(e2.clone()), vec![arg1.clone()])));
        assert!(!Expr::Call(Box::new(e1.clone()), vec![arg1.clone()])
            .alpha_eq(&Expr::Call(Box::new(e1.clone()), vec![])));
        // Expr::Member, Index, Path
        assert!(
            !Expr::Member(Box::new(e1.clone()), "f".into(), sp).alpha_eq(&Expr::Member(
                Box::new(e2.clone()),
                "f".into(),
                sp
            ))
        );
        assert!(
            !Expr::Member(Box::new(e1.clone()), "f".into(), sp).alpha_eq(&Expr::Member(
                Box::new(e1.clone()),
                "g".into(),
                sp
            ))
        );
        assert!(!Expr::Index(Box::new(e1.clone()), Box::new(e1.clone()))
            .alpha_eq(&Expr::Index(Box::new(e2.clone()), Box::new(e1.clone()))));
        assert!(!Expr::Index(Box::new(e1.clone()), Box::new(e1.clone()))
            .alpha_eq(&Expr::Index(Box::new(e1.clone()), Box::new(e2.clone()))));
        assert!(
            !Expr::Path(vec!["a".into()], vec![]).alpha_eq(&Expr::Path(vec!["b".into()], vec![]))
        );
        assert!(
            !Expr::Path(vec!["a".into()], vec![GenericArg::Type(t1.clone())])
                .alpha_eq(&Expr::Path(vec!["a".into()], vec![]))
        );
        // Expr::Given
        assert!(!Expr::Given {
            cond: Box::new(e1.clone()),
            then_block: b1.clone(),
            else_expr: None
        }
        .alpha_eq(&Expr::Given {
            cond: Box::new(e2.clone()),
            then_block: b1.clone(),
            else_expr: None
        }));
        assert!(!Expr::Given {
            cond: Box::new(e1.clone()),
            then_block: b1.clone(),
            else_expr: None
        }
        .alpha_eq(&Expr::Given {
            cond: Box::new(e1.clone()),
            then_block: b2.clone(),
            else_expr: None
        }));
        // Expr::Branch & Arm
        let arm1 = Arm {
            pattern: p1.clone(),
            guard: Some(e1.clone()),
            body: e1.clone(),
            span: sp,
        };
        let arm2 = Arm {
            pattern: p2.clone(),
            guard: Some(e1.clone()),
            body: e1.clone(),
            span: sp,
        };
        let arm3 = Arm {
            pattern: p1.clone(),
            guard: Some(e2.clone()),
            body: e1.clone(),
            span: sp,
        };
        let arm4 = Arm {
            pattern: p1.clone(),
            guard: None,
            body: e1.clone(),
            span: sp,
        };
        assert!(!arm1.alpha_eq(&arm2));
        assert!(!arm1.alpha_eq(&arm3));
        assert!(!arm1.alpha_eq(&arm4));
        assert!(!Expr::Branch {
            target: Box::new(e1.clone()),
            arms: vec![arm1.clone()]
        }
        .alpha_eq(&Expr::Branch {
            target: Box::new(e2.clone()),
            arms: vec![arm1.clone()]
        }));
        assert!(!Expr::Branch {
            target: Box::new(e1.clone()),
            arms: vec![arm1.clone()]
        }
        .alpha_eq(&Expr::Branch {
            target: Box::new(e1.clone()),
            arms: vec![]
        }));
        // Expr::While, Each, Bind, StructLiteral, Zone, Cascade, Seek
        assert!(!Expr::While {
            cond: Box::new(e1.clone()),
            body: b1.clone()
        }
        .alpha_eq(&Expr::While {
            cond: Box::new(e2.clone()),
            body: b1.clone()
        }));
        assert!(!Expr::Each {
            var: "i".into(),
            iter: Box::new(e1.clone()),
            body: b1.clone()
        }
        .alpha_eq(&Expr::Each {
            var: "j".into(),
            iter: Box::new(e1.clone()),
            body: b1.clone()
        }));
        assert!(!Expr::Each {
            var: "i".into(),
            iter: Box::new(e1.clone()),
            body: b1.clone()
        }
        .alpha_eq(&Expr::Each {
            var: "i".into(),
            iter: Box::new(e2.clone()),
            body: b1.clone()
        }));
        assert!(!Expr::Bind {
            params: vec!["a".into()],
            body: Box::new(e1.clone())
        }
        .alpha_eq(&Expr::Bind {
            params: vec!["b".into()],
            body: Box::new(e1.clone())
        }));
        assert!(!Expr::StructLiteral {
            path: t1.clone(),
            fields: vec![("x".into(), e1.clone())]
        }
        .alpha_eq(&Expr::StructLiteral {
            path: t2.clone(),
            fields: vec![("x".into(), e1.clone())]
        }));
        assert!(!Expr::StructLiteral {
            path: t1.clone(),
            fields: vec![("x".into(), e1.clone())]
        }
        .alpha_eq(&Expr::StructLiteral {
            path: t1.clone(),
            fields: vec![]
        }));
        assert!(!Expr::StructLiteral {
            path: t1.clone(),
            fields: vec![("x".into(), e1.clone())]
        }
        .alpha_eq(&Expr::StructLiteral {
            path: t1.clone(),
            fields: vec![("y".into(), e1.clone())]
        }));
        assert!(!Expr::Zone {
            name: "z1".into(),
            body: b1.clone()
        }
        .alpha_eq(&Expr::Zone {
            name: "z2".into(),
            body: b1.clone()
        }));
        assert!(!Expr::Zone {
            name: "z1".into(),
            body: b1.clone()
        }
        .alpha_eq(&Expr::Zone {
            name: "z1".into(),
            body: b2.clone()
        }));
        assert!(!Expr::Cascade {
            expr: Box::new(e1.clone()),
            context: None
        }
        .alpha_eq(&Expr::Cascade {
            expr: Box::new(e2.clone()),
            context: None
        }));
        assert!(!Expr::Seek {
            body: b1.clone(),
            catch_var: Some("e".into()),
            catch_body: None
        }
        .alpha_eq(&Expr::Seek {
            body: b2.clone(),
            catch_var: Some("e".into()),
            catch_body: None
        }));
        assert!(!Expr::Seek {
            body: b1.clone(),
            catch_var: Some("e".into()),
            catch_body: None
        }
        .alpha_eq(&Expr::Seek {
            body: b1.clone(),
            catch_var: Some("f".into()),
            catch_body: None
        }));

        // Block & Stmt
        assert!(!b1.alpha_eq(&b_empty));
        assert!(!b1.alpha_eq(&b2));
        assert!(!Stmt::Let {
            pat: p1.clone(),
            ty: Some(t1.clone()),
            init: Some(e1.clone()),
            span: sp
        }
        .alpha_eq(&Stmt::Let {
            pat: p2.clone(),
            ty: Some(t1.clone()),
            init: Some(e1.clone()),
            span: sp
        }));
        assert!(!Stmt::Let {
            pat: p1.clone(),
            ty: Some(t1.clone()),
            init: Some(e1.clone()),
            span: sp
        }
        .alpha_eq(&Stmt::Let {
            pat: p1.clone(),
            ty: None,
            init: Some(e1.clone()),
            span: sp
        }));
        assert!(!Stmt::Assign {
            target: e1.clone(),
            expr: e1.clone(),
            span: sp
        }
        .alpha_eq(&Stmt::Assign {
            target: e2.clone(),
            expr: e1.clone(),
            span: sp
        }));

        // Pattern
        assert!(!p1.alpha_eq(&p2));
        assert!(!p1.alpha_eq(&p1_mut));
        assert!(!Pattern::Variant("A".into(), vec![p1.clone()])
            .alpha_eq(&Pattern::Variant("B".into(), vec![p1.clone()])));
        assert!(!Pattern::Variant("A".into(), vec![p1.clone()])
            .alpha_eq(&Pattern::Variant("A".into(), vec![])));
        assert!(!Pattern::Struct {
            path: t1.clone(),
            fields: vec![("a".into(), p1.clone())]
        }
        .alpha_eq(&Pattern::Struct {
            path: t2.clone(),
            fields: vec![("a".into(), p1.clone())]
        }));
        assert!(!Pattern::Struct {
            path: t1.clone(),
            fields: vec![("a".into(), p1.clone())]
        }
        .alpha_eq(&Pattern::Struct {
            path: t1.clone(),
            fields: vec![]
        }));
        assert!(!Pattern::Struct {
            path: t1.clone(),
            fields: vec![("a".into(), p1.clone())]
        }
        .alpha_eq(&Pattern::Struct {
            path: t1.clone(),
            fields: vec![("b".into(), p1.clone())]
        }));
        assert!(!Pattern::Tuple(vec![p1.clone()]).alpha_eq(&Pattern::Tuple(vec![])));
        assert!(Pattern::Tuple(vec![p1.clone()]).alpha_eq(&Pattern::Tuple(vec![p1.clone()])));
        assert!(!Pattern::Or(vec![p1.clone()]).alpha_eq(&Pattern::Or(vec![])));
        assert!(!Pattern::Slice(vec![p1.clone()]).alpha_eq(&Pattern::Slice(vec![])));
        assert!(Pattern::Slice(vec![p1.clone()]).alpha_eq(&Pattern::Slice(vec![p1.clone()])));

        // Type
        assert!(!t1.alpha_eq(&t2));
        assert!(
            !Type::Path(vec!["A".into()], vec![GenericArg::Type(t1.clone())])
                .alpha_eq(&Type::Path(vec!["A".into()], vec![]))
        );
        assert!(!Type::Pointer(Box::new(t1.clone()), true)
            .alpha_eq(&Type::Pointer(Box::new(t1.clone()), false)));
        assert!(!Type::Function {
            params: vec![t1.clone()],
            ret: Box::new(t1.clone()),
            effects: vec![]
        }
        .alpha_eq(&Type::Function {
            params: vec![],
            ret: Box::new(t1.clone()),
            effects: vec![]
        }));
        assert!(!Type::Function {
            params: vec![t1.clone()],
            ret: Box::new(t1.clone()),
            effects: vec![]
        }
        .alpha_eq(&Type::Function {
            params: vec![t2.clone()],
            ret: Box::new(t1.clone()),
            effects: vec![]
        }));
        assert!(!Type::Function {
            params: vec![t1.clone()],
            ret: Box::new(t1.clone()),
            effects: vec![]
        }
        .alpha_eq(&Type::Function {
            params: vec![t1.clone()],
            ret: Box::new(t2.clone()),
            effects: vec![]
        }));

        // Reflexive (true) alpha_eq checks so unit-test instantiation covers both T and F branches
        let arg = Arg {
            label: Some("a".into()),
            value: e1.clone(),
            span: sp,
        };
        assert!(Expr::Call(Box::new(e1.clone()), vec![arg.clone()])
            .alpha_eq(&Expr::Call(Box::new(e1.clone()), vec![arg])));
        assert!(
            Expr::Path(vec!["A".into()], vec![GenericArg::Type(t1.clone())]).alpha_eq(&Expr::Path(
                vec!["A".into()],
                vec![GenericArg::Type(t1.clone())]
            ))
        );
        assert!(Expr::Given {
            cond: Box::new(e1.clone()),
            then_block: b1.clone(),
            else_expr: Some(Box::new(e2.clone()))
        }
        .alpha_eq(&Expr::Given {
            cond: Box::new(e1.clone()),
            then_block: b1.clone(),
            else_expr: Some(Box::new(e2.clone()))
        }));
        let arm = Arm {
            pattern: p1.clone(),
            guard: Some(e1.clone()),
            body: e1.clone(),
            span: sp,
        };
        assert!(Expr::Branch {
            target: Box::new(e1.clone()),
            arms: vec![arm.clone()]
        }
        .alpha_eq(&Expr::Branch {
            target: Box::new(e1.clone()),
            arms: vec![arm]
        }));
        assert!(Expr::While {
            cond: Box::new(e1.clone()),
            body: b1.clone()
        }
        .alpha_eq(&Expr::While {
            cond: Box::new(e1.clone()),
            body: b1.clone()
        }));
        assert!(Expr::Each {
            var: "i".into(),
            iter: Box::new(e1.clone()),
            body: b1.clone()
        }
        .alpha_eq(&Expr::Each {
            var: "i".into(),
            iter: Box::new(e1.clone()),
            body: b1.clone()
        }));
        assert!(Expr::Bind {
            params: vec!["x".into()],
            body: Box::new(e1.clone())
        }
        .alpha_eq(&Expr::Bind {
            params: vec!["x".into()],
            body: Box::new(e1.clone())
        }));
        assert!(Expr::StructLiteral {
            path: t1.clone(),
            fields: vec![("x".into(), e1.clone())]
        }
        .alpha_eq(&Expr::StructLiteral {
            path: t1.clone(),
            fields: vec![("x".into(), e1.clone())]
        }));
        assert!(Expr::Cascade {
            expr: Box::new(e1.clone()),
            context: None
        }
        .alpha_eq(&Expr::Cascade {
            expr: Box::new(e1.clone()),
            context: None
        }));
        assert!(Expr::Seek {
            body: b1.clone(),
            catch_var: Some("e".into()),
            catch_body: None
        }
        .alpha_eq(&Expr::Seek {
            body: b1.clone(),
            catch_var: Some("e".into()),
            catch_body: None
        }));
        assert!(Stmt::Let {
            pat: p1.clone(),
            ty: Some(t1.clone()),
            init: Some(e1.clone()),
            span: sp
        }
        .alpha_eq(&Stmt::Let {
            pat: p1.clone(),
            ty: Some(t1.clone()),
            init: Some(e1.clone()),
            span: sp
        }));
        assert!(Stmt::Assign {
            target: e1.clone(),
            expr: e1.clone(),
            span: sp
        }
        .alpha_eq(&Stmt::Assign {
            target: e1.clone(),
            expr: e1.clone(),
            span: sp
        }));
        assert!(Pattern::Variant("A".into(), vec![p1.clone()])
            .alpha_eq(&Pattern::Variant("A".into(), vec![p1.clone()])));
        assert!(Pattern::Struct {
            path: t1.clone(),
            fields: vec![("a".into(), p1.clone())]
        }
        .alpha_eq(&Pattern::Struct {
            path: t1.clone(),
            fields: vec![("a".into(), p1.clone())]
        }));
        assert!(Pattern::Or(vec![p1.clone()]).alpha_eq(&Pattern::Or(vec![p1.clone()])));
        assert!(Type::Pointer(Box::new(t1.clone()), true)
            .alpha_eq(&Type::Pointer(Box::new(t1.clone()), true)));
        assert!(Type::Function {
            params: vec![t1.clone()],
            ret: Box::new(t1.clone()),
            effects: vec![]
        }
        .alpha_eq(&Type::Function {
            params: vec![t1.clone()],
            ret: Box::new(t1.clone()),
            effects: vec![]
        }));
        assert!(Expr::Cast(Box::new(e1.clone()), t1.clone())
            .alpha_eq(&Expr::Cast(Box::new(e1.clone()), t1.clone())));
        assert!(!Expr::Cast(Box::new(e1.clone()), t1.clone())
            .alpha_eq(&Expr::Cast(Box::new(e2.clone()), t1.clone())));
        assert!(!Expr::Cast(Box::new(e1.clone()), t1.clone())
            .alpha_eq(&Expr::Cast(Box::new(e1.clone()), t2.clone())));
    }

    #[test]
    fn test_v0840_bytestr_literal_eq_hash() {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let a = Literal::ByteStr(vec![0x80, 0xff]);
        let b = Literal::ByteStr(vec![0x80, 0xff]);
        let c = Literal::ByteStr(vec![0x80, 0xfe]);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, Literal::Str("x".to_string()));
        let mut h1 = DefaultHasher::new();
        let mut h2 = DefaultHasher::new();
        a.hash(&mut h1);
        b.hash(&mut h2);
        assert_eq!(h1.finish(), h2.finish());
    }

    #[test]
    fn test_v0950_array_expr_alpha_eq() {
        use super::{AlphaEq, Expr, Literal};
        let a = Expr::Array(vec![
            Expr::Literal(Literal::Int(1)),
            Expr::Literal(Literal::Int(2)),
        ]);
        let b = Expr::Array(vec![
            Expr::Literal(Literal::Int(1)),
            Expr::Literal(Literal::Int(2)),
        ]);
        let c = Expr::Array(vec![
            Expr::Literal(Literal::Int(1)),
            Expr::Literal(Literal::Int(3)),
        ]);
        let d = Expr::Array(vec![Expr::Literal(Literal::Int(1))]);
        assert!(a.alpha_eq(&b));
        assert!(!a.alpha_eq(&c));
        assert!(!a.alpha_eq(&d));
    }

    #[test]
    fn test_v0960_array_repeat_expr_alpha_eq() {
        use super::{AlphaEq, Expr, Literal};
        let a = Expr::ArrayRepeat(
            Box::new(Expr::Literal(Literal::Int(1))),
            Box::new(Expr::Literal(Literal::Int(3))),
        );
        let b = Expr::ArrayRepeat(
            Box::new(Expr::Literal(Literal::Int(1))),
            Box::new(Expr::Literal(Literal::Int(3))),
        );
        let c = Expr::ArrayRepeat(
            Box::new(Expr::Literal(Literal::Int(2))),
            Box::new(Expr::Literal(Literal::Int(3))),
        );
        let d = Expr::ArrayRepeat(
            Box::new(Expr::Literal(Literal::Int(1))),
            Box::new(Expr::Literal(Literal::Int(4))),
        );
        assert!(a.alpha_eq(&b));
        assert!(!a.alpha_eq(&c));
        assert!(!a.alpha_eq(&d));
    }
}
