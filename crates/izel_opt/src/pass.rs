/// A transformation pass on the intermediate representation.
pub trait Pass<IR> {
    fn name(&self) -> &str;
    fn run(&self, ir: &mut IR) -> bool; // returns true if any changes were made
}

/// Manages the execution of multiple optimization passes.
pub struct PassManager<IR> {
    pub passes: Vec<Box<dyn Pass<IR>>>,
}

impl<IR> Default for PassManager<IR> {
    fn default() -> Self {
        Self::new()
    }
}

impl<IR> PassManager<IR> {
    pub fn new() -> Self {
        Self { passes: Vec::new() }
    }

    pub fn add<P: 'static + Pass<IR>>(&mut self, pass: P) {
        self.passes.push(Box::new(pass));
    }

    pub fn run(&self, ir: &mut IR) {
        const MAX_ITERATIONS: usize = 64;
        let mut changed = true;
        let mut iter = 0;
        while changed && iter < MAX_ITERATIONS {
            changed = false;
            for pass in &self.passes {
                if pass.run(ir) {
                    changed = true;
                }
            }
            iter += 1;
        }
    }
}

/// A simple identity pass that does nothing.
pub struct IdentityPass;

impl<IR> Pass<IR> for IdentityPass {
    fn name(&self) -> &str {
        "identity"
    }

    fn run(&self, _ir: &mut IR) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct AlwaysChangedPass(Arc<AtomicUsize>);

    impl Pass<()> for AlwaysChangedPass {
        fn name(&self) -> &str {
            "always-changed"
        }

        fn run(&self, _ir: &mut ()) -> bool {
            self.0.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    #[test]
    fn test_pass_manager_stops_at_max_iterations() {
        let hits = Arc::new(AtomicUsize::new(0));
        let pass = AlwaysChangedPass(Arc::clone(&hits));
        assert_eq!(pass.name(), "always-changed");
        let mut pm = PassManager::default();
        pm.add(pass);
        let mut ir = ();
        pm.run(&mut ir);
        assert_eq!(hits.load(Ordering::SeqCst), 64);

        let id = IdentityPass;
        assert_eq!(Pass::<()>::name(&id), "identity");
        let mut pm_idle = PassManager::new();
        pm_idle.add(id);
        pm_idle.run(&mut ir);
    }
}
