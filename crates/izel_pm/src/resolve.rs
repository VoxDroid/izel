use crate::manifest::{Dependency, RegistryConfig};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim().trim_start_matches('^');
        let mut parts = trimmed.split('.');
        let major = parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .ok_or_else(|| format!("Invalid semver major in '{}'", raw))?;
        let minor = parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .ok_or_else(|| format!("Invalid semver minor in '{}'", raw))?;
        let patch = parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .ok_or_else(|| format!("Invalid semver patch in '{}'", raw))?;
        if parts.next().is_some() {
            return Err(format!("Invalid semver '{}'", raw));
        }
        Ok(Self {
            major,
            minor,
            patch,
        })
    }

    pub fn satisfies_caret(&self, req: SemVer) -> bool {
        if *self < req {
            return false;
        }
        if req.major > 0 {
            self.major == req.major
        } else if req.minor > 0 {
            self.major == 0 && self.minor == req.minor
        } else {
            self.major == 0 && self.minor == 0 && self.patch == req.patch
        }
    }
}

pub fn resolve_dependency_graph(
    root_deps: &[(&str, &str)],
    edges: &BTreeMap<(&str, &str), Vec<(&str, &str)>>,
    available: &BTreeMap<&str, Vec<&str>>,
) -> Result<BTreeMap<String, String>, String> {
    let mut constraints: BTreeMap<String, Vec<SemVer>> = BTreeMap::new();
    let mut queue: VecDeque<(String, String)> = VecDeque::new();
    for (name, req) in root_deps {
        queue.push_back(((*name).to_string(), (*req).to_string()));
    }

    let mut selected: BTreeMap<String, String> = BTreeMap::new();

    while let Some((name, req_str)) = queue.pop_front() {
        let req = SemVer::parse(&req_str)?;
        constraints.entry(name.clone()).or_default().push(req);

        let candidates = available
            .get(name.as_str())
            .ok_or_else(|| format!("Package '{}' not found in registry", name))?;

        let mut parsed_candidates: Vec<(SemVer, &str)> = Vec::new();
        for &cand_str in candidates {
            parsed_candidates.push((SemVer::parse(cand_str)?, cand_str));
        }
        parsed_candidates.sort_by_key(|a| std::cmp::Reverse(a.0));

        let reqs = &constraints[&name];
        let chosen = parsed_candidates
            .into_iter()
            .find(|(ver, _)| reqs.iter().all(|r| ver.satisfies_caret(*r)))
            .ok_or_else(|| format!("Version conflict for package '{}'", name))?;

        let changed = selected.get(&name).map(|v| v.as_str()) != Some(chosen.1);
        if changed {
            selected.insert(name.clone(), chosen.1.to_string());
            if let Some(next_deps) = edges.get(&(name.as_str(), chosen.1)) {
                for (dep_name, dep_req) in next_deps {
                    queue.push_back(((*dep_name).to_string(), (*dep_req).to_string()));
                }
            }
        }
    }

    Ok(selected)
}

pub fn resolve_with_cache(
    deps: &HashMap<String, Dependency>,
    registry: &RegistryConfig,
    cache_dir: &Path,
    offline: bool,
) -> Result<Vec<String>, String> {
    let mut resolved = Vec::new();
    let mut names: Vec<&String> = deps.keys().collect();
    names.sort();

    for name in names {
        if let Dependency::Version(version) = &deps[name] {
            let bad_seg = |s: &str| {
                s.is_empty()
                    || s.contains("..")
                    || s.contains('/')
                    || s.contains('\\')
                    || s.chars().any(|c| c.is_control())
            };
            if bad_seg(name) || bad_seg(version) {
                return Err(format!(
                    "Invalid package identifier or version for cache lookup: {}@{}",
                    name, version
                ));
            }
            let cached = cache_dir.join(format!("{}-{}.izpkg", name, version));
            if cached.exists() {
                resolved.push(cached.to_string_lossy().into_owned());
            } else if offline {
                return Err(format!(
                    "Package {}@{} not found in offline cache",
                    name, version
                ));
            } else {
                resolved.push(fetch_package(name, version, registry)?);
            }
        }
    }
    Ok(resolved)
}

pub fn resolve_dependencies(
    deps: &std::collections::HashMap<String, Dependency>,
) -> Result<(), String> {
    resolve_dependencies_with_registry(deps, &RegistryConfig::default()).map(|_| ())
}

pub fn resolve_dependencies_with_registry(
    deps: &std::collections::HashMap<String, Dependency>,
    registry: &RegistryConfig,
) -> Result<Vec<String>, String> {
    let mut resolved_downloads = Vec::new();
    for (name, dep) in deps {
        match dep {
            Dependency::Version(v) => {
                println!(
                    "Resolving {} v{} via public registry index {}...",
                    name, v, registry.index
                );
                let url = fetch_package(name, v, registry)?;
                resolved_downloads.push(url);
            }
            Dependency::Path(p) => {
                println!("Resolving {} via local path {}...", name, p);
            }
        }
    }
    Ok(resolved_downloads)
}

pub fn fetch_package(
    name: &str,
    version: &str,
    registry: &RegistryConfig,
) -> Result<String, String> {
    let download_url = build_download_url(&registry.download, name, version);
    println!(
        "Fetching {}@{} from public registry via {}",
        name, version, download_url
    );
    Ok(download_url)
}

pub fn build_download_url(download_base: &str, name: &str, version: &str) -> String {
    let base = download_base.trim_end_matches('/');
    format!("{}/{}/{}", base, name, version)
}

/// IEP-008: Deterministic 64-bit FNV-1a package integrity digest (`fnv1a64:<16-hex>`).
pub fn compute_package_checksum(name: &str, version: &str, source: &str) -> String {
    const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;
    let mut hash = FNV_OFFSET_BASIS;
    for part in [
        name.as_bytes(),
        b"@",
        version.as_bytes(),
        b":",
        source.as_bytes(),
    ] {
        for &byte in part {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
    }
    format!("fnv1a64:{:016x}", hash)
}

/// IEP-008: Verify that every resolved package exists in the lockfile with matching version and checksum.
pub fn verify_lockfile_integrity(
    resolved: &BTreeMap<String, String>,
    locked: &BTreeMap<String, (String, String)>,
    source: &str,
) -> Result<(), String> {
    for (name, version) in resolved {
        let (locked_ver, locked_sum) = locked
            .get(name)
            .ok_or_else(|| format!("Lockfile missing resolved package '{}'", name))?;
        if locked_ver != version {
            return Err(format!(
                "Lockfile version mismatch for '{}': locked {} != resolved {}",
                name, locked_ver, version
            ));
        }
        let expected = compute_package_checksum(name, version, source);
        if locked_sum != &expected {
            return Err(format!(
                "Lockfile checksum mismatch for '{}@{}': locked {} != expected {}",
                name, version, locked_sum, expected
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{build_download_url, resolve_dependencies_with_registry};
    use crate::manifest::{Dependency, RegistryConfig};
    use std::collections::HashMap;

    #[test]
    fn build_download_url_normalizes_trailing_slash() {
        let url = build_download_url("https://registry.izel.dev/crates/", "std", "1.0.0");
        assert_eq!(url, "https://registry.izel.dev/crates/std/1.0.0");
    }

    #[test]
    fn resolve_dependencies_uses_public_registry_for_versions() {
        let mut deps = HashMap::new();
        deps.insert("std".to_string(), Dependency::Version("1.0.0".to_string()));
        deps.insert(
            "core".to_string(),
            Dependency::Path("{ path = \"../core\" }".to_string()),
        );

        let registry = RegistryConfig {
            index: "https://registry.izel.dev/index".to_string(),
            api: "https://registry.izel.dev/api/v1".to_string(),
            download: "https://registry.izel.dev/crates".to_string(),
        };

        let resolved = resolve_dependencies_with_registry(&deps, &registry)
            .expect("resolution should succeed");
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0], "https://registry.izel.dev/crates/std/1.0.0");
    }

    #[test]
    fn iep008_lockfile_integrity_verifies_valid_and_detects_tampering() {
        use super::{compute_package_checksum, verify_lockfile_integrity};
        use std::collections::BTreeMap;

        let source = "https://registry.izel.dev/index";
        let sum = compute_package_checksum("izel-math", "0.6.0", source);
        assert!(sum.starts_with("fnv1a64:"));
        assert_eq!(sum.len(), 24);

        let mut resolved = BTreeMap::new();
        resolved.insert("izel-math".to_string(), "0.6.0".to_string());

        let mut locked = BTreeMap::new();
        locked.insert("izel-math".to_string(), ("0.6.0".to_string(), sum.clone()));
        assert!(verify_lockfile_integrity(&resolved, &locked, source).is_ok());

        // Missing package
        let empty: BTreeMap<String, (String, String)> = BTreeMap::new();
        let err_missing = verify_lockfile_integrity(&resolved, &empty, source).unwrap_err();
        assert!(err_missing.contains("missing resolved package"));

        // Version mismatch
        let mut wrong_ver = BTreeMap::new();
        wrong_ver.insert("izel-math".to_string(), ("0.5.1".to_string(), sum));
        let err_ver = verify_lockfile_integrity(&resolved, &wrong_ver, source).unwrap_err();
        assert!(err_ver.contains("version mismatch"));

        // Tampered checksum
        let mut tampered = BTreeMap::new();
        tampered.insert(
            "izel-math".to_string(),
            ("0.6.0".to_string(), "fnv1a64:0000000000000000".to_string()),
        );
        let err_sum = verify_lockfile_integrity(&resolved, &tampered, source).unwrap_err();
        assert!(err_sum.contains("checksum mismatch"));
    }

    #[test]
    fn test_v0291_caret_zero_zero_and_bad_cache_segments() {
        let v001 = super::SemVer::parse("0.0.1").unwrap();
        let v002 = super::SemVer::parse("0.0.2").unwrap();
        assert!(v001.satisfies_caret(v001));
        assert!(!v002.satisfies_caret(v001));

        let dir = std::env::temp_dir();
        let reg = crate::manifest::RegistryConfig::default();
        let mut deps = std::collections::HashMap::new();
        deps.insert(
            "../evil".to_string(),
            crate::manifest::Dependency::Version("1.0.0".to_string()),
        );
        let err = super::resolve_with_cache(&deps, &reg, &dir, true).unwrap_err();
        assert!(err.contains("Invalid package identifier"));

        let mut deps2 = std::collections::HashMap::new();
        deps2.insert(
            "ok".to_string(),
            crate::manifest::Dependency::Version("1.0/0".to_string()),
        );
        let err2 = super::resolve_with_cache(&deps2, &reg, &dir, true).unwrap_err();
        assert!(err2.contains("Invalid package identifier"));
    }
}
