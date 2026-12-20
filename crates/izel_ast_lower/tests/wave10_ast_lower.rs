use izel_ast_lower::Lowerer;
use izel_lexer::{Token, TokenKind};
use izel_parser::cst::{NodeKind, SyntaxElement, SyntaxNode};
use izel_span::{BytePos, SourceId, Span};

#[test]
fn wave10_ast_lower_rlib_type_branches() {
    let sp = |lo: u32, hi: u32| Span {
        source_id: SourceId(0),
        lo: BytePos(lo),
        hi: BytePos(hi),
    };
    let tok = |kind: TokenKind, lo: u32, hi: u32| {
        SyntaxElement::Token(Token {
            kind,
            span: sp(lo, hi),
        })
    };
    let arg_type = SyntaxNode::new(NodeKind::Type, vec![tok(TokenKind::Ident, 0, 3)]);
    let garg = SyntaxNode::new(NodeKind::GenericArg, vec![SyntaxElement::Node(arg_type)]);
    let gargs = SyntaxNode::new(NodeKind::GenericArgs, vec![SyntaxElement::Node(garg)]);
    let unnamed_generic_ty = SyntaxNode::new(
        NodeKind::Type,
        vec![
            SyntaxElement::Node(SyntaxNode::new(NodeKind::Block, vec![])),
            SyntaxElement::Node(gargs),
        ],
    );
    let param = SyntaxNode::new(
        NodeKind::Param,
        vec![
            tok(TokenKind::Ident, 4, 5),
            SyntaxElement::Node(unnamed_generic_ty),
        ],
    );
    let forge = SyntaxNode::new(
        NodeKind::ForgeDecl,
        vec![
            tok(TokenKind::Ident, 6, 7),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ParamPart,
                vec![SyntaxElement::Node(param)],
            )),
        ],
    );
    let root = SyntaxNode::new(NodeKind::SourceFile, vec![SyntaxElement::Node(forge)]);
    let _ = Lowerer::new("i64 x f").lower_module(&root);
}

#[test]
fn wave11_ast_lower_rlib_split_branches() {
    let sp = |lo: u32, hi: u32| Span {
        source_id: SourceId(0),
        lo: BytePos(lo),
        hi: BytePos(hi),
    };
    let tok = |kind: TokenKind, lo: u32, hi: u32| {
        SyntaxElement::Token(Token {
            kind,
            span: sp(lo, hi),
        })
    };
    // L626 F: ExprStmt whose first child is a Token before a Node (and an ExprStmt with only a Token)
    let expr_stmt_tok_only = SyntaxNode::new(
        NodeKind::ExprStmt,
        vec![
            tok(TokenKind::Whitespace, 0, 1),
            tok(TokenKind::Ident, 1, 2),
        ],
    );
    let block = SyntaxNode::new(
        NodeKind::Block,
        vec![SyntaxElement::Node(expr_stmt_tok_only)],
    );
    let forge = SyntaxNode::new(
        NodeKind::ForgeDecl,
        vec![tok(TokenKind::Ident, 3, 4), SyntaxElement::Node(block)],
    );
    let root = SyntaxNode::new(NodeKind::SourceFile, vec![SyntaxElement::Node(forge)]);
    let _ = Lowerer::new(" 1 f").lower_module(&root);

    // L826 F (PathExpr nested in Type) + L826 false-both (Block nested in Type) + L848 F (args non-empty, name empty AND args empty)
    let path_inner = SyntaxNode::new(NodeKind::PathExpr, vec![tok(TokenKind::Ident, 0, 3)]);
    let ty_with_path = SyntaxNode::new(NodeKind::Type, vec![SyntaxElement::Node(path_inner)]);
    let param2 = SyntaxNode::new(
        NodeKind::Param,
        vec![
            tok(TokenKind::Ident, 4, 5),
            SyntaxElement::Node(ty_with_path),
        ],
    );
    let forge2 = SyntaxNode::new(
        NodeKind::ForgeDecl,
        vec![
            tok(TokenKind::Ident, 6, 7),
            SyntaxElement::Node(SyntaxNode::new(
                NodeKind::ParamPart,
                vec![SyntaxElement::Node(param2)],
            )),
        ],
    );
    let root2 = SyntaxNode::new(NodeKind::SourceFile, vec![SyntaxElement::Node(forge2)]);
    let _ = Lowerer::new("i64 x f").lower_module(&root2);
}
