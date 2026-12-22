use izel_pm::manifest::parse_manifest;
use izel_pm::resolve::resolve_dependency_graph;
use std::collections::BTreeMap;

#[test]
fn wave11_pm_rlib_manifest_and_resolve_splits() {
    // manifest.rs L259: malformed key-value line without '='
    assert!(parse_manifest("[package]\nnot_a_kv_line\n").is_err());
    // resolve.rs L69: invalid SemVer requirement
    let edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
    let available: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    assert!(resolve_dependency_graph(&[("foo", "not-semver")], &edges, &available).is_err());

    // v0.53.0: cover whitespace & glob chars in is_bad_pkg_segment (rlib)
    let mut m_ws = parse_manifest("[package]\nname = \"a\"\nversion = \"0.1.0\"\n").unwrap();
    m_ws.dependencies.insert(
        "bad name".to_string(),
        izel_pm::Dependency::Version("1.0.0".to_string()),
    );
    assert!(izel_pm::resolve::resolve_with_cache(
        &m_ws.dependencies,
        &m_ws.registry,
        &std::env::temp_dir(),
        true
    )
    .is_err());

    let mut m_glob = parse_manifest("[package]\nname = \"a\"\nversion = \"0.1.0\"\n").unwrap();
    m_glob.dependencies.insert(
        "bad*glob".to_string(),
        izel_pm::Dependency::Version("1.0.0".to_string()),
    );
    assert!(izel_pm::resolve::resolve_with_cache(
        &m_glob.dependencies,
        &m_glob.registry,
        &std::env::temp_dir(),
        true
    )
    .is_err());

    let mut m_ctrl = parse_manifest("[package]\nname = \"a\"\nversion = \"0.1.0\"\n").unwrap();
    m_ctrl.dependencies.insert(
        "bad\x01ctrl".to_string(),
        izel_pm::Dependency::Version("1.0.0".to_string()),
    );
    assert!(izel_pm::resolve::resolve_with_cache(
        &m_ctrl.dependencies,
        &m_ctrl.registry,
        &std::env::temp_dir(),
        true
    )
    .is_err());
}
