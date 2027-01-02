//! Standalone AOT C-ABI static runtime library (`libizel_rt.a` / `izel_rt.lib`).
//!
//! Compiles the single-source-of-truth runtime modules from `izel_codegen` into a
//! zero-LLVM static library linked by `izelc --emit bin`.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

#[path = "../../izel_codegen/src/rt_core.rs"]
mod rt_core;
#[path = "../../izel_codegen/src/sys_runtime.rs"]
mod sys_runtime;

pub use rt_core::*;
pub use sys_runtime::*;
