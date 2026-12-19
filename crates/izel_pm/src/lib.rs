#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
pub mod lockfile;
pub mod manifest;
pub mod resolve;
pub mod sha256;

pub use lockfile::{
    compute_registry_sha256, generate_lockfile, parse_lockfile, render_lockfile,
    verify_project_lockfile, LockedPackage, Lockfile, LockfileVerificationReport, LOCKFILE_VERSION,
};
pub use manifest::{
    extract_path_from_dep, parse_manifest, Dependency, Manifest, PackageInfo, RegistryConfig,
};
pub use resolve::{
    build_download_url, fetch_package, resolve_dependencies, resolve_dependencies_with_registry,
    resolve_dependency_graph, resolve_with_cache, SemVer,
};
pub use sha256::{sha256_directory, sha256_hex, sha256_prefixed, Sha256};
