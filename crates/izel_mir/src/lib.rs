//! Mid-level Intermediate Representation (MIR) for Izel.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use petgraph::graph::{DiGraph, NodeIndex};

pub type BlockId = NodeIndex;

pub mod lower;
pub mod optim;

use izel_typeck::type_system::Type;

#[derive(Debug, Clone)]
pub struct MirBody {
    pub blocks: DiGraph<BasicBlock, ControlFlow>,
    pub entry: BlockId,
    pub locals: Vec<LocalData>,
    pub arg_count: usize,
    pub instr_spans: std::collections::HashMap<(BlockId, usize), u32>,
}

#[derive(Debug, Clone)]
pub struct LocalData {
    pub name: String,
    pub ty: Type,
}

impl LocalData {
    pub fn int_bit_width(&self) -> Option<u32> {
        use izel_typeck::type_system::PrimType;
        match self.ty {
            Type::Prim(PrimType::I8 | PrimType::U8) => Some(8),
            Type::Prim(PrimType::I16 | PrimType::U16) => Some(16),
            Type::Prim(PrimType::I32 | PrimType::U32) => Some(32),
            Type::Prim(PrimType::I64 | PrimType::U64) => Some(64),
            Type::Prim(PrimType::I128 | PrimType::U128) => Some(128),
            _ => None,
        }
    }

    pub fn is_integer(&self) -> bool {
        self.int_bit_width().is_some()
    }

    pub fn is_unsigned_integer(&self) -> bool {
        use izel_typeck::type_system::PrimType;
        matches!(
            self.ty,
            Type::Prim(
                PrimType::U8 | PrimType::U16 | PrimType::U32 | PrimType::U64 | PrimType::U128
            )
        )
    }

    pub fn is_bool(&self) -> bool {
        use izel_typeck::type_system::PrimType;
        matches!(self.ty, Type::Prim(PrimType::Bool))
    }
}

#[derive(Debug, Clone)]
pub struct BasicBlock {
    pub instructions: Vec<Instruction>,
    pub terminator: Option<Terminator>,
}

#[derive(Debug, Clone)]
pub enum Instruction {
    Assign(Local, Rvalue),
    Phi(Local, Vec<(BlockId, Local)>),
    Call(Option<Local>, String, Vec<Operand>),
    StorageLive(Local),
    StorageDead(Local),
    /// Runtime contract assertion: if operand is false, abort with message.
    Assert(Operand, String),
    /// Enter a memory zone — allocator becomes active.
    ZoneEnter(String),
    /// Exit a memory zone — bulk deallocation.
    ZoneExit(String),
}

#[derive(Debug, Clone)]
pub enum Terminator {
    Return(Option<Operand>),
    Goto(BlockId),
    SwitchInt(Operand, Vec<(u128, BlockId)>, BlockId),
    Abort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Local(pub usize);

#[derive(Debug, Clone)]
pub struct Place {
    pub local: Local,
    // Add projections later for fields/deref
}

#[derive(Debug, Clone, PartialEq)]
pub enum Rvalue {
    Use(Operand),
    Binary(BinOp, Operand, Operand),
    Unary(UnOp, Operand),
    Cast(Operand),
    Array(Vec<Operand>),
    Ref(Local, bool), // bool is mut
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    Copy(Local),
    Move(Local),
    Constant(Constant),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Constant {
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(String),
    Bytes(Vec<u8>),
    Nil,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnOp {
    Not,
    Neg,
}

#[derive(Debug, Clone)]
pub enum ControlFlow {
    Unconditional,
    Conditional(bool),
}

impl Default for MirBody {
    fn default() -> Self {
        Self::new()
    }
}

impl MirBody {
    pub fn new() -> Self {
        let mut blocks = DiGraph::new();
        let entry = blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        });

        Self {
            blocks,
            entry,
            locals: Vec::new(),
            arg_count: 0,
            instr_spans: std::collections::HashMap::new(),
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0292_coverage_tests {
    use super::*;
    use izel_typeck::type_system::{PrimType, Type};

    #[test]
    fn test_v0292_local_data_int_helpers() {
        for (ty, width, is_int, is_unsigned) in [
            (Type::Prim(PrimType::I8), Some(8), true, false),
            (Type::Prim(PrimType::U8), Some(8), true, true),
            (Type::Prim(PrimType::I16), Some(16), true, false),
            (Type::Prim(PrimType::U16), Some(16), true, true),
            (Type::Prim(PrimType::I32), Some(32), true, false),
            (Type::Prim(PrimType::U32), Some(32), true, true),
            (Type::Prim(PrimType::I64), Some(64), true, false),
            (Type::Prim(PrimType::U64), Some(64), true, true),
            (Type::Prim(PrimType::I128), Some(128), true, false),
            (Type::Prim(PrimType::U128), Some(128), true, true),
            (Type::Prim(PrimType::Bool), None, false, false),
        ] {
            let ld = LocalData {
                name: "v".to_string(),
                ty,
            };
            assert_eq!(ld.int_bit_width(), width);
            assert_eq!(ld.is_integer(), is_int);
            assert_eq!(ld.is_unsigned_integer(), is_unsigned);
        }
    }
}
