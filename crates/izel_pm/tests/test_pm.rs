use izel_pm::{
    build_download_url, parse_manifest, resolve_dependencies, resolve_dependencies_with_registry,
    Dependency,
};
use std::collections::HashMap;

#[test]
fn parse_manifest_reads_registry_section() {
    let input = r#"
[package]
name = "demo"
version = "0.1.0"

[registry]
index = "https://registry.example/index"
api = "https://registry.example/api/v1"
download = "https://registry.example/crates"

[dependencies]
std = "1.0.0"
"#;

    let manifest = parse_manifest(input).expect("manifest parse should succeed");
    assert_eq!(manifest.registry.index, "https://registry.example/index");
    assert_eq!(manifest.registry.api, "https://registry.example/api/v1");
    assert_eq!(
        manifest.registry.download,
        "https://registry.example/crates"
    );
}

#[test]
fn build_download_url_uses_public_registry_shape() {
    let url = build_download_url("https://registry.izel.dev/crates", "std", "1.0.0");
    assert_eq!(url, "https://registry.izel.dev/crates/std/1.0.0");
}

#[test]
fn resolve_dependencies_collects_registry_downloads() {
    let manifest = parse_manifest(include_str!("../../../Izel.toml"))
        .expect("workspace manifest should parse");

    let resolved = resolve_dependencies_with_registry(&manifest.dependencies, &manifest.registry)
        .expect("resolution should succeed");

    assert!(
        resolved.iter().any(|url| url.contains("/std/1.0.0")),
        "expected std version dependency to resolve from registry"
    );
}

#[test]
fn resolve_dependencies_wrapper_uses_default_registry() {
    let mut deps = HashMap::new();
    deps.insert("std".to_string(), Dependency::Version("1.0.0".to_string()));

    resolve_dependencies(&deps).expect("default-registry resolution should succeed");
}

#[test]
fn resolve_dependencies_skips_path_deps_for_downloads() {
    let registry = parse_manifest(include_str!("../../../Izel.toml"))
        .expect("workspace manifest should parse")
        .registry;

    let mut deps = HashMap::new();
    deps.insert("std".to_string(), Dependency::Version("1.0.0".to_string()));
    deps.insert(
        "core".to_string(),
        Dependency::Path("{ path = \"../core\" }".to_string()),
    );

    let resolved =
        resolve_dependencies_with_registry(&deps, &registry).expect("resolution should succeed");

    assert_eq!(resolved.len(), 1);
    assert!(resolved[0].contains("/std/1.0.0"));
}

#[test]
fn parse_manifest_reports_parse_error_for_invalid_input() {
    let invalid = "[package\nname = \"demo\"";
    let err = parse_manifest(invalid).expect_err("invalid manifest should fail");
    assert!(err.contains("Failed to parse manifest"));
}

#[test]
fn parse_manifest_ignores_unknown_sections_and_preserves_defaults() {
    let input = r#"
[package]
name = "demo"
version = "0.1.0"

[custom]
feature = "on"
"#;

    let manifest = parse_manifest(input).expect("manifest parse should succeed");
    assert_eq!(manifest.package.name, "demo");
    assert_eq!(manifest.package.version, "0.1.0");
    assert_eq!(manifest.registry.index, "https://registry.izel.dev/index");
}

#[test]
fn parse_manifest_accepts_whitespace_only_input() {
    let manifest = parse_manifest("  \n\n   ").expect("whitespace input should parse");
    assert!(manifest.package.name.is_empty());
    assert!(manifest.package.version.is_empty());
    assert!(manifest.dependencies.is_empty());
}

#[test]
fn resolve_diamond_dependencies_unifies_compatible_versions() {
    use izel_pm::{resolve_dependency_graph, SemVer};
    use std::collections::BTreeMap;

    assert!(SemVer::parse("1.2").is_err());
    assert!(SemVer::parse("1.2.3.4").is_err());
    assert!(SemVer::parse("0.2.1")
        .unwrap()
        .satisfies_caret(SemVer::parse("0.2.0").unwrap()));
    assert!(!SemVer::parse("0.3.0")
        .unwrap()
        .satisfies_caret(SemVer::parse("0.2.0").unwrap()));

    let mut available = BTreeMap::new();
    available.insert("a", vec!["1.0.0"]);
    available.insert("b", vec!["1.0.0"]);
    available.insert("c", vec!["1.2.0", "1.4.2", "2.0.0"]);

    let mut edges = BTreeMap::new();
    edges.insert(("a", "1.0.0"), vec![("c", "^1.2.0")]);
    edges.insert(("b", "1.0.0"), vec![("c", "^1.4.0")]);

    let resolved =
        resolve_dependency_graph(&[("a", "^1.0.0"), ("b", "^1.0.0")], &edges, &available)
            .expect("diamond dependencies should unify to 1.4.2");
    assert_eq!(resolved.get("c").map(String::as_str), Some("1.4.2"));

    // Incompatible diamond constraints must fail cleanly.
    let mut bad_edges = BTreeMap::new();
    bad_edges.insert(("a", "1.0.0"), vec![("c", "^1.0.0")]);
    bad_edges.insert(("b", "1.0.0"), vec![("c", "^2.0.0")]);
    let err = resolve_dependency_graph(&[("a", "^1.0.0"), ("b", "^1.0.0")], &bad_edges, &available)
        .expect_err("conflicting diamond versions should error");
    assert!(err.contains("Version conflict for package 'c'"));
}

#[test]
fn resolve_with_cache_handles_offline_hits_misses_and_online_fallback() {
    use izel_pm::{resolve_with_cache, RegistryConfig};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let cache_dir = std::env::temp_dir().join(format!("izel_pm_cache_{}", unique));
    fs::create_dir_all(&cache_dir).unwrap();
    let cached_pkg = cache_dir.join("std-1.0.0.izpkg");
    fs::write(&cached_pkg, b"cached").unwrap();

    let mut deps = HashMap::new();
    deps.insert("std".to_string(), Dependency::Version("1.0.0".to_string()));
    deps.insert(
        "local".to_string(),
        Dependency::Path("../local".to_string()),
    );
    let registry = RegistryConfig::default();

    let offline_hit = resolve_with_cache(&deps, &registry, &cache_dir, true)
        .expect("cached package should resolve offline");
    assert_eq!(offline_hit.len(), 1);
    assert!(offline_hit[0].ends_with("std-1.0.0.izpkg"));

    deps.insert("net".to_string(), Dependency::Version("0.5.0".to_string()));
    let offline_miss = resolve_with_cache(&deps, &registry, &cache_dir, true)
        .expect_err("uncached package should fail offline");
    assert!(offline_miss.contains("not found in offline cache"));

    let online = resolve_with_cache(&deps, &registry, &cache_dir, false)
        .expect("uncached package should fall back to registry online");
    assert_eq!(online.len(), 2);
    assert!(online[0].contains("/net/0.5.0"));

    let _ = fs::remove_dir_all(&cache_dir);
}

#[test]
fn resolve_dependency_graph_reports_invalid_semver_and_missing_package() {
    use izel_pm::resolve_dependency_graph;
    use std::collections::BTreeMap;

    let mut available = BTreeMap::new();
    available.insert("a", vec!["bad.1.0", "1.bad.0", "1.0.0"]);
    let edges = BTreeMap::new();

    let err_major = resolve_dependency_graph(&[("a", "^1.0.0")], &edges, &available)
        .expect_err("invalid major version should fail");
    assert!(err_major.contains("Invalid semver major"));

    let mut available_minor = BTreeMap::new();
    available_minor.insert("a", vec!["1.bad.0"]);
    let err_minor = resolve_dependency_graph(&[("a", "^1.0.0")], &edges, &available_minor)
        .expect_err("invalid minor version should fail");
    assert!(err_minor.contains("Invalid semver minor"));

    let err_missing = resolve_dependency_graph(&[("missing", "^1.0.0")], &edges, &available_minor)
        .expect_err("missing package should fail");
    assert!(err_missing.contains("not found in registry"));
}

#[test]
fn v0730_backtracks_past_candidate_depending_on_missing_package() {
    use izel_pm::resolve::resolve_dependency_graph;
    use std::collections::BTreeMap;
    let mut available = BTreeMap::new();
    available.insert("app", vec!["1.1.0", "1.0.0"]);
    available.insert("ok_dep", vec!["1.0.0"]);

    let mut edges = BTreeMap::new();
    edges.insert(("app", "1.1.0"), vec![("ghost_pkg", "^1.0.0")]);
    edges.insert(("app", "1.0.0"), vec![("ok_dep", "^1.0.0")]);

    let resolved = resolve_dependency_graph(&[("app", "^1.0.0")], &edges, &available)
        .expect("should backtrack from 1.1.0 to 1.0.0 when ghost_pkg is missing");
    assert_eq!(resolved.get("app").map(String::as_str), Some("1.0.0"));
    assert_eq!(resolved.get("ok_dep").map(String::as_str), Some("1.0.0"));
}
