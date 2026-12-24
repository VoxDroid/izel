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

    let reg = izel_pm::RegistryConfig::default();
    assert!(izel_pm::resolve::fetch_package("../evil", "1.0.0", &reg).is_err());
    assert!(izel_pm::resolve::fetch_package("ok", "1..0/bad", &reg).is_err());

    #[cfg(unix)]
    {
        let base = std::env::temp_dir().join(format!("izel_v0540_pm_sym_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let real = base.join("real");
        let sym = base.join("sym");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("foo-1.0.0.izpkg"), b"x").unwrap();
        std::os::unix::fs::symlink(&real, &sym).unwrap();
        let mut m =
            parse_manifest("[package]\nname = \"a\\\"'#b\"\nversion = '1.0\\\"#0' # c\n").unwrap();
        m.dependencies.insert(
            "foo".to_string(),
            izel_pm::Dependency::Version("1.0.0".to_string()),
        );
        assert!(
            izel_pm::resolve::resolve_with_cache(&m.dependencies, &m.registry, &sym, true).is_err()
        );

        let spec = izel_pm::manifest::GitDepSpec {
            url: "https://example.com/repo.git".to_string(),
            branch: None,
            tag: None,
            rev: None,
        };
        assert!(izel_pm::resolve::fetch_git_dependency("foo", &spec, &sym, true).is_err());

        let cache = base.join("cache_with_sym_git");
        std::fs::create_dir_all(&cache).unwrap();
        std::os::unix::fs::symlink(&real, cache.join("git")).unwrap();
        assert!(izel_pm::resolve::fetch_git_dependency("foo", &spec, &cache, false).is_err());
        assert!(izel_pm::resolve::fetch_package("a#b", "1.0.0", &reg).is_err());
        assert!(izel_pm::resolve::fetch_package("ok", "1:0", &reg).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn test_v0680_resolve_deduplicates_duplicate_edges_rlib() {
    let mut available = std::collections::BTreeMap::new();
    available.insert("a", vec!["1.0.0"]);
    available.insert("b", vec!["1.0.0"]);
    let mut edges = std::collections::BTreeMap::new();
    edges.insert(("a", "1.0.0"), vec![("b", "^1.0.0"), ("b", "^1.0.0")]);
    let root_deps: Vec<(&str, &str)> = vec![("a", "^1.0.0"); 130];
    let resolved =
        izel_pm::resolve::resolve_dependency_graph(&root_deps, &edges, &available).unwrap();
    assert_eq!(resolved.get("a").map(String::as_str), Some("1.0.0"));
    assert_eq!(resolved.get("b").map(String::as_str), Some("1.0.0"));
}
