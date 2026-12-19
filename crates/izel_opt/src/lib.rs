#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
pub mod pass;
pub mod passes;

pub use pass::{IdentityPass, Pass, PassManager};

use izel_mir::MirBody;
use passes::{
    AlgebraicSimplifyPass, CfgSimplifyPass, ConstFoldPass, CopyPropPass, DcePass, DsePass,
    EscapePass, GvnPass, InlinePass, IterFusePass, JumpThreadPass, LicmPass, SccpPass, SroaPass,
    TcoPass,
};

/// Build the default MIR optimizer pipeline.
pub fn default_mir_pass_manager() -> PassManager<MirBody> {
    let mut pm = PassManager::new();
    pm.add(CopyPropPass);
    pm.add(ConstFoldPass);
    pm.add(SccpPass);
    pm.add(JumpThreadPass);
    pm.add(AlgebraicSimplifyPass);
    pm.add(DcePass);
    pm.add(DsePass);
    pm.add(CfgSimplifyPass);
    pm.add(InlinePass);
    pm.add(LicmPass);
    pm.add(TcoPass);
    pm.add(IterFusePass);
    pm.add(EscapePass);
    pm.add(SroaPass);
    pm.add(GvnPass);
    pm
}

/// Optimize a single MIR body using the full pass manager.
pub fn optimize_mir(body: &mut MirBody) {
    default_mir_pass_manager().run(body);
}

/// Optimize a module of named MIR bodies, including cross-function inlining and self-TCO.
pub fn optimize_mir_module(bodies: &mut [(String, MirBody)]) {
    let pm = default_mir_pass_manager();
    let _ = izel_mir::optim::Inline::run_module(bodies);
    for (name, body) in bodies.iter_mut() {
        let _ = izel_mir::optim::Tco::run_for_name(body, name);
        pm.run(body);
    }
}
