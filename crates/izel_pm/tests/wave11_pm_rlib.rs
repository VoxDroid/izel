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
}
