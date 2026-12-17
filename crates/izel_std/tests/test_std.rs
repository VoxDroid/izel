use izel_std::{is_runtime_backed, runtime_std_modules, StdModuleStatus};
use std::path::PathBuf;

#[test]
fn runtime_std_modules_are_backed_and_present() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let modules = runtime_std_modules();
    assert_eq!(modules.len(), 16);
    for entry in modules {
        assert_eq!(entry.status, StdModuleStatus::RuntimeBacked);
        assert!(is_runtime_backed(entry.name));
        assert!(
            root.join(entry.path).exists(),
            "expected runtime std module to exist: {}",
            entry.path
        );
    }
    assert!(!is_runtime_backed("nonexistent_module"));
    assert_ne!(StdModuleStatus::RuntimeBacked, StdModuleStatus::SpecFixture);
}

#[test]
fn critical_standard_library_files_exist() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std");
    let required = [
        "iter.iz",
        "witness.iz",
        "thread.iz",
        "sync.iz",
        "atomic.iz",
        "test.iz",
        "bench.iz",
        "mock.iz",
    ];

    for name in required {
        let path = root.join(name);
        assert!(
            path.exists(),
            "expected std surface file to exist: {:?}",
            path
        );
    }
}
