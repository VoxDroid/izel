//! DWARF debug information emission via LLVM `DIBuilder` (`izelc -g`).

use inkwell::basic_block::BasicBlock as LlvmBasicBlock;
use inkwell::context::Context;
use inkwell::debug_info::{
    AsDIScope, DICompileUnit, DIFile, DIFlags, DIFlagsConstants, DILocation, DISubprogram, DIType,
    DWARFEmissionKind, DWARFSourceLanguage, DebugInfoBuilder,
};
use inkwell::module::{FlagBehavior, Module};
use inkwell::values::{FunctionValue, PointerValue};
use izel_mir::{Local, MirBody};
use izel_typeck::type_system::{PrimType, Type};
use std::collections::HashMap;

// Standard DWARF base-type encoding constants (DW_ATE_*).
const DW_ATE_BOOLEAN: u32 = 0x02;
const DW_ATE_FLOAT: u32 = 0x04;
const DW_ATE_SIGNED: u32 = 0x05;
const DW_ATE_UNSIGNED: u32 = 0x07;

/// Manages LLVM `DIBuilder` state for a single Izel compilation unit.
pub struct DebugEmitter<'ctx> {
    pub dibuilder: DebugInfoBuilder<'ctx>,
    pub compile_unit: DICompileUnit<'ctx>,
    pub file: DIFile<'ctx>,
    pub is_optimized: bool,
}

impl<'ctx> DebugEmitter<'ctx> {
    /// Initialize DWARF debug info metadata and module flags on `module`.
    pub fn new(
        context: &'ctx Context,
        module: &Module<'ctx>,
        filename: &str,
        directory: &str,
        is_optimized: bool,
    ) -> Self {
        let i32_type = context.i32_type();
        module.add_basic_value_flag(
            "Debug Info Version",
            FlagBehavior::Warning,
            i32_type.const_int(3, false),
        );
        module.add_basic_value_flag(
            "Dwarf Version",
            FlagBehavior::Warning,
            i32_type.const_int(4, false),
        );

        let (dibuilder, compile_unit) = module.create_debug_info_builder(
            true,
            DWARFSourceLanguage::Rust,
            filename,
            directory,
            concat!("izelc ", env!("CARGO_PKG_VERSION")),
            is_optimized,
            "",
            0,
            "",
            DWARFEmissionKind::Full,
            0,
            false,
            false,
            "",
            "",
        );
        let file = compile_unit.get_file();

        Self {
            dibuilder,
            compile_unit,
            file,
            is_optimized,
        }
    }

    /// Convert a byte offset in `source` to 1-indexed `(line, column)`.
    pub fn line_col(source: &str, byte_offset: u32) -> (u32, u32) {
        let mut clamped = (byte_offset as usize).min(source.len());
        while clamped > 0 && !source.is_char_boundary(clamped) {
            clamped -= 1;
        }
        let prefix = &source[..clamped];
        let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32 + 1;
        let col = prefix
            .rsplit('\n')
            .next()
            .map(|s| s.chars().count() as u32 + 1)
            .unwrap_or(1);
        (line, col)
    }

    /// Map an Izel [`Type`] to a DWARF [`DIType`]. Returns `None` for `void`.
    pub fn di_type_for(&self, ty: &Type) -> Option<DIType<'ctx>> {
        let basic = match ty {
            Type::Prim(PrimType::Void) => return None,
            Type::Prim(PrimType::Bool) => {
                self.dibuilder
                    .create_basic_type("bool", 8, DW_ATE_BOOLEAN, DIFlags::ZERO)
            }
            Type::Prim(PrimType::I8) => {
                self.dibuilder
                    .create_basic_type("i8", 8, DW_ATE_SIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::I16) => {
                self.dibuilder
                    .create_basic_type("i16", 16, DW_ATE_SIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::I32) => {
                self.dibuilder
                    .create_basic_type("i32", 32, DW_ATE_SIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::I64) => {
                self.dibuilder
                    .create_basic_type("i64", 64, DW_ATE_SIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::U8) => {
                self.dibuilder
                    .create_basic_type("u8", 8, DW_ATE_UNSIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::U16) => {
                self.dibuilder
                    .create_basic_type("u16", 16, DW_ATE_UNSIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::U32) => {
                self.dibuilder
                    .create_basic_type("u32", 32, DW_ATE_UNSIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::U64) => {
                self.dibuilder
                    .create_basic_type("u64", 64, DW_ATE_UNSIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::F32) => {
                self.dibuilder
                    .create_basic_type("f32", 32, DW_ATE_FLOAT, DIFlags::ZERO)
            }
            Type::Prim(PrimType::F64) => {
                self.dibuilder
                    .create_basic_type("f64", 64, DW_ATE_FLOAT, DIFlags::ZERO)
            }
            Type::Prim(PrimType::I128) => {
                self.dibuilder
                    .create_basic_type("i128", 128, DW_ATE_SIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::U128) => {
                self.dibuilder
                    .create_basic_type("u128", 128, DW_ATE_UNSIGNED, DIFlags::ZERO)
            }
            Type::Prim(PrimType::Str) => {
                let byte_ty = self
                    .dibuilder
                    .create_basic_type("u8", 8, DW_ATE_UNSIGNED, DIFlags::ZERO)
                    .expect("u8 basic type")
                    .as_type();
                return Some(
                    self.dibuilder
                        .create_pointer_type(
                            "str",
                            byte_ty,
                            64,
                            64,
                            inkwell::AddressSpace::default(),
                        )
                        .as_type(),
                );
            }
            Type::Pointer(inner, _, _) => {
                let pointee = self.di_type_for(inner).unwrap_or_else(|| {
                    self.dibuilder
                        .create_basic_type("u8", 8, DW_ATE_UNSIGNED, DIFlags::ZERO)
                        .expect("u8 basic type")
                        .as_type()
                });
                return Some(
                    self.dibuilder
                        .create_pointer_type(
                            "ptr",
                            pointee,
                            64,
                            64,
                            inkwell::AddressSpace::default(),
                        )
                        .as_type(),
                );
            }
            _ => self
                .dibuilder
                .create_basic_type("izel_val", 64, DW_ATE_SIGNED, DIFlags::ZERO),
        };
        basic.ok().map(|b| b.as_type())
    }

    /// Create and attach a `DISubprogram` to `function`, returning the subprogram
    /// and its entry `DILocation`.
    #[allow(clippy::too_many_arguments)]
    pub fn attach_function(
        &self,
        context: &'ctx Context,
        function: FunctionValue<'ctx>,
        izel_name: &str,
        linkage_name: &str,
        line: u32,
        col: u32,
        ret_type: &Type,
        param_types: &[&Type],
    ) -> (DISubprogram<'ctx>, DILocation<'ctx>) {
        let di_ret = self.di_type_for(ret_type);
        let di_params: Vec<DIType<'ctx>> = param_types
            .iter()
            .filter_map(|t| self.di_type_for(t))
            .collect();
        let subroutine_type =
            self.dibuilder
                .create_subroutine_type(self.file, di_ret, &di_params, DIFlags::ZERO);
        let subprogram = self.dibuilder.create_function(
            self.file.as_debug_info_scope(),
            izel_name,
            Some(linkage_name),
            self.file,
            line,
            subroutine_type,
            false,
            true,
            line,
            DIFlags::PUBLIC,
            self.is_optimized,
        );
        function.set_subprogram(subprogram);
        let loc = self.dibuilder.create_debug_location(
            context,
            line,
            col,
            subprogram.as_debug_info_scope(),
            None,
        );
        (subprogram, loc)
    }

    /// Emit `llvm.dbg.declare` metadata for function parameters and named locals.
    #[allow(clippy::too_many_arguments)]
    pub fn declare_locals(
        &self,
        context: &'ctx Context,
        subprogram: DISubprogram<'ctx>,
        line: u32,
        col: u32,
        param_count: usize,
        body: &MirBody,
        locals: &HashMap<Local, PointerValue<'ctx>>,
        entry_bb: LlvmBasicBlock<'ctx>,
    ) {
        let scope = subprogram.as_debug_info_scope();
        let loc = self
            .dibuilder
            .create_debug_location(context, line, col, scope, None);

        for (idx, local_data) in body.locals.iter().enumerate() {
            let Some(&ptr) = locals.get(&Local(idx)) else {
                continue;
            };
            let Some(di_ty) = self.di_type_for(&local_data.ty) else {
                continue;
            };
            if idx < param_count {
                let name = if local_data.name.is_empty() {
                    format!("arg{idx}")
                } else {
                    local_data.name.clone()
                };
                let var = self.dibuilder.create_parameter_variable(
                    scope,
                    &name,
                    (idx + 1) as u32,
                    self.file,
                    line,
                    di_ty,
                    true,
                    DIFlags::ZERO,
                );
                if let Some(term) = entry_bb.get_terminator() {
                    self.dibuilder.insert_declare_before_instruction(
                        ptr,
                        Some(var),
                        None,
                        loc,
                        term,
                    );
                } else {
                    self.dibuilder
                        .insert_declare_at_end(ptr, Some(var), None, loc, entry_bb);
                }
            } else if !local_data.name.is_empty()
                && !local_data.name.starts_with("tmp")
                && !local_data.name.starts_with("_tmp")
            {
                let var = self.dibuilder.create_auto_variable(
                    scope,
                    &local_data.name,
                    self.file,
                    line,
                    di_ty,
                    true,
                    DIFlags::ZERO,
                    0,
                );
                if let Some(term) = entry_bb.get_terminator() {
                    self.dibuilder.insert_declare_before_instruction(
                        ptr,
                        Some(var),
                        None,
                        loc,
                        term,
                    );
                } else {
                    self.dibuilder
                        .insert_declare_at_end(ptr, Some(var), None, loc, entry_bb);
                }
            }
        }
    }

    /// Finalize all DWARF metadata in the compile unit.
    pub fn finalize(&self) {
        self.dibuilder.finalize();
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0292_tests {
    use super::*;

    #[test]
    fn test_v0292_debug_info_all_types_and_utf8_line_col() {
        let ctx = Context::create();
        let module = ctx.create_module("dbg_test");
        let emitter = DebugEmitter::new(&ctx, &module, "test.iz", "/tmp", false);

        // Non-UTF-8 char boundary clamping in line_col
        let src = "a\néb";
        assert_eq!(DebugEmitter::line_col(src, 3), (2, 1));
        assert_eq!(DebugEmitter::line_col(src, 99), (2, 3));

        // Cover every di_type_for arm
        assert!(emitter.di_type_for(&Type::Prim(PrimType::Void)).is_none());
        assert!(emitter
            .di_type_for(&Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ))
            .is_some());
        assert!(emitter
            .di_type_for(&Type::Pointer(
                Box::new(Type::Prim(PrimType::Void)),
                true,
                izel_typeck::type_system::Lifetime::Static,
            ))
            .is_some());
        for ty in [
            Type::Prim(PrimType::Bool),
            Type::Prim(PrimType::I8),
            Type::Prim(PrimType::I16),
            Type::Prim(PrimType::I32),
            Type::Prim(PrimType::I64),
            Type::Prim(PrimType::U8),
            Type::Prim(PrimType::U16),
            Type::Prim(PrimType::U32),
            Type::Prim(PrimType::U64),
            Type::Prim(PrimType::F32),
            Type::Prim(PrimType::F64),
            Type::Prim(PrimType::I128),
            Type::Prim(PrimType::U128),
            Type::Prim(PrimType::Str),
            Type::Error,
        ] {
            assert!(emitter.di_type_for(&ty).is_some());
        }
        emitter.finalize();
    }

    #[test]
    fn test_v0292_debug_info_attach_function_declare_locals_and_finalize() {
        use izel_mir::{Local, LocalData, MirBody};
        let context = Context::create();
        let module = context.create_module("di_v0292");
        let builder = context.create_builder();
        let emitter = DebugEmitter::new(&context, &module, "test.iz", ".", false);
        let i64_ty = context.i64_type();
        let fn_ty = i64_ty.fn_type(&[i64_ty.into()], false);
        let func = module.add_function("foo", fn_ty, None);
        let entry = context.append_basic_block(func, "entry");
        builder.position_at_end(entry);
        let a_ptr = builder.build_alloca(i64_ty, "a").unwrap();
        let b_ptr = builder.build_alloca(i64_ty, "b").unwrap();
        builder
            .build_return(Some(&i64_ty.const_int(0, false)))
            .unwrap();

        let (sp, _loc) = emitter.attach_function(
            &context,
            func,
            "foo",
            "foo",
            1,
            1,
            &Type::Prim(PrimType::I64),
            &[&Type::Prim(PrimType::I64)],
        );
        let mut mir = MirBody::new();
        mir.locals.push(LocalData {
            name: "a".into(),
            ty: Type::Prim(PrimType::I64),
        });
        mir.locals.push(LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let mut ptrs = std::collections::HashMap::new();
        ptrs.insert(Local(0), a_ptr);
        ptrs.insert(Local(1), b_ptr);
        emitter.declare_locals(&context, sp, 1, 1, 1, &mir, &ptrs, entry);
        emitter.finalize();
    }

    #[test]
    fn test_v0292_debug_info_unterminated_block_missing_local_unit_and_unnamed_param() {
        use izel_mir::{Local, LocalData, MirBody};
        use izel_typeck::type_system::{PrimType, Type};
        use std::collections::HashMap;

        let ctx = Context::create();
        let module = ctx.create_module("di_unterm");
        let di = DebugEmitter::new(&ctx, &module, "unterm.iz", "/tmp", false);
        let fn_ty = ctx.i64_type().fn_type(&[ctx.i64_type().into()], false);
        let func = module.add_function("f_unterm", fn_ty, None);
        let entry = ctx.append_basic_block(func, "entry");
        let builder = ctx.create_builder();
        builder.position_at_end(entry);
        let p0 = builder.build_alloca(ctx.i64_type(), "p0").unwrap();
        let p_void = builder.build_alloca(ctx.i8_type(), "p_void").unwrap();
        let v_auto = builder.build_alloca(ctx.i64_type(), "my_var").unwrap();

        let i64_t = Type::Prim(PrimType::I64);
        let (subprogram, _) =
            di.attach_function(&ctx, func, "f_unterm", "f_unterm", 1, 1, &i64_t, &[&i64_t]);
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: String::new(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "missing_ptr".into(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "void_var".into(),
            ty: Type::Prim(PrimType::Void),
        });
        body.locals.push(LocalData {
            name: "my_var".into(),
            ty: Type::Prim(PrimType::I64),
        });

        let mut locals = HashMap::new();
        let v_empty = builder.build_alloca(ctx.i64_type(), "e").unwrap();
        let v_tmp = builder.build_alloca(ctx.i64_type(), "t").unwrap();
        let v_under = builder.build_alloca(ctx.i64_type(), "u").unwrap();
        let v_utmp = builder.build_alloca(ctx.i64_type(), "ut").unwrap();
        body.locals.push(LocalData {
            name: String::new(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "tmp0".into(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "_hidden".into(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "_tmp0".into(),
            ty: Type::Prim(PrimType::I64),
        });

        locals.insert(Local(0), p0);
        locals.insert(Local(2), p_void);
        locals.insert(Local(3), v_auto);
        locals.insert(Local(4), v_empty);
        locals.insert(Local(5), v_tmp);
        locals.insert(Local(6), v_under);
        locals.insert(Local(7), v_utmp);

        di.declare_locals(&ctx, subprogram, 1, 1, 1, &body, &locals, entry);
        builder
            .build_return(Some(&ctx.i64_type().const_int(0, false)))
            .unwrap();
        di.finalize();
    }
}
