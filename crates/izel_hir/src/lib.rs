#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use izel_parser::ast;
use izel_resolve::DefId;
use izel_span::Span;
use izel_typeck::type_system::Type;

pub mod lower;

#[derive(Debug, Clone)]
pub struct HirModule {
    pub items: Vec<HirItem>,
}

#[derive(Debug, Clone)]
pub enum HirItem {
    Forge(Box<HirForge>),
    Shape(HirShape),
    Scroll(HirScroll),
    Echo(HirEcho),
    Ward(HirWard),
    Draw(HirDraw),
    Bridge(HirBridge),
}

#[derive(Debug, Clone)]
pub struct HirEcho {
    pub body: HirBlock,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirShape {
    pub name: String,
    pub def_id: DefId,
    pub fields: Vec<String>,
    pub field_types: Vec<(String, Type)>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirVariant {
    pub name: String,
    pub fields: Vec<(String, Type)>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirScroll {
    pub name: String,
    pub def_id: DefId,
    pub variants: Vec<HirVariant>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirWard {
    pub name: String,
    pub items: Vec<HirItem>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirBridge {
    pub abi: Option<String>,
    pub items: Vec<HirForge>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirDraw {
    pub path: Vec<String>,
    pub def_id: Option<DefId>,
    pub is_wildcard: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirForge {
    pub name: String,
    pub name_span: Span,
    pub def_id: DefId,
    pub params: Vec<HirParam>,
    pub ret_type: Type,
    pub attributes: Vec<ast::Attribute>,
    pub body: Option<HirBlock>,
    pub requires: Vec<HirExpr>,
    pub ensures: Vec<HirExpr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirParam {
    pub name: String,
    pub def_id: DefId,
    pub ty: Type,
    pub default_value: Option<HirExpr>,
    pub is_variadic: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct HirBlock {
    pub stmts: Vec<HirStmt>,
    pub expr: Option<Box<HirExpr>>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum HirStmt {
    Let {
        name: String,
        def_id: DefId,
        ty: Type,
        init: Option<HirExpr>,
        span: Span,
    },
    Assign {
        def_id: DefId,
        expr: HirExpr,
        span: Span,
    },
    AssignTarget {
        target: HirExpr,
        expr: HirExpr,
        span: Span,
    },
    Expr(HirExpr),
}

#[derive(Debug, Clone)]
pub struct HirArm {
    pub pattern: ast::Pattern,
    pub bindings: Vec<(String, DefId, Type)>,
    pub guard: Option<HirExpr>,
    pub body: HirExpr,
}

#[derive(Debug, Clone)]
pub enum HirExpr {
    Literal(ast::Literal),
    Ident(String, DefId, Type, Span),
    Binary(ast::BinaryOp, Box<HirExpr>, Box<HirExpr>, Type),
    Unary(ast::UnaryOp, Box<HirExpr>, Type),
    Call(Box<HirExpr>, Vec<HirExpr>, Vec<HirExpr>, Type),
    Block {
        block: HirBlock,
        ty: Type,
    },
    Given {
        cond: Box<HirExpr>,
        then_block: HirBlock,
        else_expr: Option<Box<HirExpr>>,
        ty: Type,
    },
    Branch {
        target: Box<HirExpr>,
        arms: Vec<HirArm>,
        ty: Type,
    },
    While {
        cond: Box<HirExpr>,
        body: HirBlock,
    },
    Loop {
        body: HirBlock,
    },
    Each {
        var: String,
        iter: Box<HirExpr>,
        body: HirBlock,
    },
    Raw(Box<HirExpr>, Type),
    Bind {
        params: Vec<String>,
        body: Box<HirExpr>,
        ty: Type,
    },
    Break,
    Next,
    Return(Option<Box<HirExpr>>),
    Zone {
        name: String,
        body: HirBlock,
        ty: Type,
    },
    Cascade {
        expr: Box<HirExpr>,
        context: Option<Box<HirExpr>>,
        ty: Type,
    },
    Seek {
        body: HirBlock,
        catch_var: Option<String>,
        catch_body: Option<HirBlock>,
        ty: Type,
    },
    Tide(Box<HirExpr>, Type),
    Cast(Box<HirExpr>, Type),
    WitnessNew(ast::GenericArg, Type),
    Array(Vec<HirExpr>, Type),
    ArrayRepeat(Box<HirExpr>, Box<HirExpr>, Type),
}
