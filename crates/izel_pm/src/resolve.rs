use crate::manifest::{Dependency, GitDepSpec, RegistryConfig};
use crate::sha256::Sha256;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    fn parse_core_num(part: &str) -> Option<u64> {
        if part.is_empty()
            || !part.bytes().all(|b| b.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
        part.parse::<u64>().ok()
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let trimmed = trimmed.strip_prefix('^').unwrap_or(trimmed);
        let mut parts = trimmed.split('.');
        let major = parts
            .next()
            .and_then(Self::parse_core_num)
            .ok_or_else(|| format!("Invalid semver major in '{}'", raw))?;
        let minor = parts
            .next()
            .and_then(Self::parse_core_num)
            .ok_or_else(|| format!("Invalid semver minor in '{}'", raw))?;
        let patch = parts
            .next()
            .and_then(Self::parse_core_num)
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

const DEFAULT_MAX_BACKTRACK_STEPS: usize = 10_000;
pub fn resolve_dependency_graph(
    root_deps: &[(&str, &str)],
    edges: &BTreeMap<(&str, &str), Vec<(&str, &str)>>,
    available: &BTreeMap<&str, Vec<&str>>,
) -> Result<BTreeMap<String, String>, String> {
    resolve_dependency_graph_with_budget(root_deps, edges, available, DEFAULT_MAX_BACKTRACK_STEPS)
}

pub fn resolve_dependency_graph_with_budget(
    root_deps: &[(&str, &str)],
    edges: &BTreeMap<(&str, &str), Vec<(&str, &str)>>,
    available: &BTreeMap<&str, Vec<&str>>,
    max_steps: usize,
) -> Result<BTreeMap<String, String>, String> {
    let mut pending: Vec<(String, SemVer)> = Vec::with_capacity(root_deps.len());
    for (name, req_str) in root_deps {
        pending.push(((*name).to_string(), SemVer::parse(req_str)?));
    }
    let mut edge_targets: HashSet<&str> = HashSet::new();
    for deps in edges.values() {
        for (dep_name, _) in deps {
            edge_targets.insert(*dep_name);
        }
    }
    let mut selected: BTreeMap<String, (SemVer, String)> = BTreeMap::new();
    let mut failed_states: HashSet<FailedStateKey> = HashSet::new();
    let mut conflict_pkg: Option<String> = None;
    let mut missing_pkg: Option<String> = None;
    let mut steps_remaining = max_steps;
    if solve_backtrack(
        &pending,
        &mut selected,
        edges,
        available,
        &edge_targets,
        &mut failed_states,
        &mut conflict_pkg,
        &mut missing_pkg,
        &mut steps_remaining,
    )? {
        Ok(selected.into_iter().map(|(k, (_, v))| (k, v)).collect())
    } else if let Some(pkg) = conflict_pkg {
        Err(format!("Version conflict for package '{}'", pkg))
    } else {
        let pkg = missing_pkg.unwrap_or_default();
        Err(format!("Package '{}' not found in registry", pkg))
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_backtrack(
    pending: &[(String, SemVer)],
    selected: &mut BTreeMap<String, (SemVer, String)>,
    edges: &BTreeMap<(&str, &str), Vec<(&str, &str)>>,
    available: &BTreeMap<&str, Vec<&str>>,
    edge_targets: &HashSet<&str>,
    failed_states: &mut HashSet<FailedStateKey>,
    conflict_pkg: &mut Option<String>,
    missing_pkg: &mut Option<String>,
    steps_remaining: &mut usize,
) -> Result<bool, String> {
    let Some(((name, req), rest)) = pending.split_first() else {
        return Ok(true);
    };

    if let Some((ver, _)) = selected.get(name) {
        if ver.satisfies_caret(*req) {
            return solve_backtrack(
                rest,
                selected,
                edges,
                available,
                edge_targets,
                failed_states,
                conflict_pkg,
                missing_pkg,
                steps_remaining,
            );
        }
        *conflict_pkg = Some(name.clone());
        return Ok(false);
    }

    let key_selected: Vec<(String, SemVer)> = selected
        .iter()
        .filter(|(k, _)| {
            edge_targets.contains(k.as_str()) || pending.iter().any(|(pn, _)| pn == *k)
        })
        .map(|(k, (v, _))| (k.clone(), *v))
        .collect();
    let mut key_pending: Vec<(String, SemVer)> = pending.to_vec();
    key_pending.sort();
    key_pending.dedup();
    let state_key = (key_selected, key_pending);
    if failed_states.contains(&state_key) {
        return Ok(false);
    }

    if *steps_remaining == 0 {
        return Err("Dependency resolution exceeded backtrack step budget".to_string());
    }
    *steps_remaining -= 1;

    let Some(candidates) = available.get(name.as_str()).filter(|c| !c.is_empty()) else {
        *missing_pkg = Some(name.clone());
        failed_states.insert(state_key);
        return Ok(false);
    };
    let mut parsed_candidates: Vec<(SemVer, &str)> = Vec::with_capacity(candidates.len());
    for &cand_str in candidates {
        parsed_candidates.push((SemVer::parse(cand_str)?, cand_str));
    }
    parsed_candidates.sort_by_key(|a| std::cmp::Reverse(a.0));

    let mut matched_any = false;
    for (ver, ver_str) in parsed_candidates {
        if !ver.satisfies_caret(*req) {
            continue;
        }
        matched_any = true;
        let mut next_pending: Vec<(String, SemVer)> = rest.to_vec();
        if let Some(next_deps) = edges.get(&(name.as_str(), ver_str)) {
            for (dep_name, dep_req) in next_deps {
                next_pending.push(((*dep_name).to_string(), SemVer::parse(dep_req)?));
            }
        }
        selected.insert(name.clone(), (ver, ver_str.to_string()));
        if solve_backtrack(
            &next_pending,
            selected,
            edges,
            available,
            edge_targets,
            failed_states,
            conflict_pkg,
            missing_pkg,
            steps_remaining,
        )? {
            return Ok(true);
        }
        selected.remove(name);
    }

    if !matched_any {
        *conflict_pkg = Some(name.clone());
    }
    failed_states.insert(state_key);
    Ok(false)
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
        match &deps[name] {
            Dependency::Version(version) => {
                if is_bad_pkg_segment(name) || is_bad_pkg_segment(version) {
                    return Err(format!(
                        "Invalid package identifier or version for cache lookup: {}@{}",
                        name, version
                    ));
                }
                let cache_root_ok = std::fs::symlink_metadata(cache_dir).is_ok_and(|m| m.is_dir());
                let cached = cache_dir.join(format!("{}-{}.izpkg", name, version));
                if cache_root_ok && std::fs::symlink_metadata(&cached).is_ok_and(|m| m.is_file()) {
                    resolved.push(cached.to_string_lossy().into_owned());
                } else if offline {
                    return Err(format!(
                        "Package {}@{} not found in offline cache",
                        name, version
                    ));
                } else {
                    resolved.push(fetch_package_validated(name, version, registry));
                }
            }
            Dependency::Git(spec) => {
                let checkout = fetch_git_dependency(name, spec, cache_dir, offline)?;
                resolved.push(checkout.to_string_lossy().into_owned());
            }
            Dependency::Path(_) => {}
        }
    }
    Ok(resolved)
}

type FailedStateKey = (Vec<(String, SemVer)>, Vec<(String, SemVer)>);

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
    let mut sorted_deps: Vec<(&String, &Dependency)> = deps.iter().collect();
    sorted_deps.sort_by_key(|(a, _)| *a);
    for (name, dep) in sorted_deps {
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
            Dependency::Git(spec) => {
                println!(
                    "Resolving {} via git {} ({})...",
                    name,
                    spec.url,
                    spec.ref_label()
                );
                resolved_downloads.push(spec.canonical_source());
            }
        }
    }
    Ok(resolved_downloads)
}

const SCRUBBED_GIT_ENV_VARS: &[&str] = &[
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_INDEX_FILE",
];

fn hardened_git_command() -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    for var in SCRUBBED_GIT_ENV_VARS {
        cmd.env_remove(var);
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.symlinks=false",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "submodule.recurse=false",
            "-c",
            "transfer.fsckObjects=true",
            "-c",
            "fetch.fsckObjects=true",
        ]);
    cmd
}

pub fn git_cache_dir_for_source(cache_dir: &Path, name: &str, canonical_source: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(canonical_source.as_bytes());
    let hex = hasher.finalize_hex();
    cache_dir
        .join("git")
        .join(format!("{}-{}", name, &hex[..16]))
}

pub fn git_cache_checkout_dir(cache_dir: &Path, name: &str, spec: &GitDepSpec) -> PathBuf {
    git_cache_dir_for_source(cache_dir, name, &spec.canonical_source())
}

pub fn validate_git_url(url: &str) -> Result<(), String> {
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("Invalid git dependency URL: '{}'", url));
    }
    if url.starts_with('-') {
        return Err(format!(
            "Invalid git dependency URL (leading dash): '{}'",
            url
        ));
    }
    let allowed = url.starts_with("https://")
        || url.starts_with("ssh://")
        || url.starts_with("git@")
        || url.starts_with("file://");
    if !allowed {
        return Err(format!(
            "Unsupported git dependency URL scheme '{}'; expected https://, ssh://, git@, or file://",
            url
        ));
    }
    Ok(())
}

pub fn validate_git_ref(kind: &str, value: &str) -> Result<(), String> {
    let valid_chars = value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'));
    let bad_segment = value.split('/').any(|seg| {
        seg.is_empty() || seg.starts_with('.') || seg.ends_with('.') || seg.ends_with(".lock")
    });
    let bad_rev = kind == "rev"
        && (!value.bytes().all(|b| b.is_ascii_hexdigit()) || !(12..=64).contains(&value.len()));
    if value.is_empty()
        || !valid_chars
        || value.starts_with('-')
        || value.contains("..")
        || bad_segment
        || bad_rev
    {
        return Err(format!("Invalid git dependency {}: '{}'", kind, value));
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    static FORCE_GIT_CMD_FAIL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

fn run_git_cmd(
    cmd: &mut Command,
    prefix: &str,
    name: &str,
) -> Result<std::process::Output, String> {
    #[cfg(test)]
    {
        let v = FORCE_GIT_CMD_FAIL.with(|c| c.get());
        if v == 1 {
            FORCE_GIT_CMD_FAIL.with(|c| c.set(0));
            return Err(format!("{} '{}': injected git spawn error", prefix, name));
        } else if v > 1 {
            FORCE_GIT_CMD_FAIL.with(|c| c.set(v - 1));
        }
    }
    match cmd.output() {
        Ok(out) => Ok(out),
        Err(e) => Err(format!("{} '{}': {}", prefix, name, e)),
    }
}

pub(crate) fn is_bad_pkg_segment(s: &str) -> bool {
    s.is_empty()
        || s == "."
        || s.contains("..")
        || s.contains('/')
        || s.contains('\\')
        || s.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '*' | '?' | '[' | ']' | '#' | '%' | '&' | ':')
        })
}

pub fn fetch_git_dependency(
    name: &str,
    spec: &GitDepSpec,
    cache_dir: &Path,
    offline: bool,
) -> Result<PathBuf, String> {
    if is_bad_pkg_segment(name) {
        return Err(format!("Invalid git dependency package name: '{}'", name));
    }
    validate_git_url(&spec.url)?;
    if let Some(tag) = &spec.tag {
        validate_git_ref("tag", tag)?;
    }
    if let Some(branch) = &spec.branch {
        validate_git_ref("branch", branch)?;
    }
    if let Some(rev) = &spec.rev {
        validate_git_ref("rev", rev)?;
    }
    let ref_count = usize::from(spec.tag.is_some())
        + usize::from(spec.branch.is_some())
        + usize::from(spec.rev.is_some());
    if ref_count > 1 {
        return Err(format!(
            "git dependency '{}' can specify at most one of 'tag', 'branch', or 'rev'",
            name
        ));
    }
    if std::fs::symlink_metadata(cache_dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!(
            "Refusing to use symlinked cache directory {}",
            cache_dir.display()
        ));
    }
    let git_cache_parent = cache_dir.join("git");
    if let Ok(meta) = std::fs::symlink_metadata(&git_cache_parent) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refusing to use symlinked git cache directory '{}'",
                git_cache_parent.display()
            ));
        }
    }
    let checkout_dir = git_cache_checkout_dir(cache_dir, name, spec);
    let verify_checkout = |dir: &std::path::Path| -> bool {
        let gdir = dir.join(".git");
        if !(std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
            && std::fs::symlink_metadata(&gdir).is_ok_and(|m| m.is_dir()))
        {
            return false;
        }
        let git_safe = || {
            let mut c = hardened_git_command();
            c.arg("-C").arg(dir);
            c
        };
        let remote_ok = git_safe()
            .args(["remote", "get-url", "origin"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == spec.url);
        let head_opt = git_safe()
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .to_ascii_lowercase()
            });
        let rev_ok = match (&spec.rev, head_opt) {
            (Some(expected_rev), Some(head)) => {
                let exp = expected_rev.to_ascii_lowercase();
                head.starts_with(exp.as_str())
            }
            (None, Some(head)) => match (spec.tag.as_deref(), spec.branch.as_deref()) {
                (Some(tag), _) => {
                    let target = format!("refs/tags/{}^{{commit}}", tag);
                    git_safe()
                        .args(["rev-parse", "--verify", &target])
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .is_some_and(|o| {
                            String::from_utf8_lossy(&o.stdout)
                                .trim()
                                .to_ascii_lowercase()
                                == head
                        })
                }
                (None, Some(branch)) => {
                    let target = format!("refs/heads/{}^{{commit}}", branch);
                    git_safe()
                        .args(["rev-parse", "--verify", &target])
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .is_some_and(|o| {
                            String::from_utf8_lossy(&o.stdout)
                                .trim()
                                .to_ascii_lowercase()
                                == head
                        })
                }
                (None, None) => true,
            },
            _ => false,
        };
        let clean_ok = git_safe()
            .args(["status", "--porcelain"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .is_some_and(|o| o.stdout.is_empty());
        remote_ok && rev_ok && clean_ok
    };
    let git_dir = checkout_dir.join(".git");
    if std::fs::symlink_metadata(&checkout_dir).is_ok_and(|m| m.is_dir())
        && std::fs::symlink_metadata(&git_dir).is_ok_and(|m| m.is_dir())
    {
        if verify_checkout(&checkout_dir) {
            return Ok(checkout_dir);
        }
        if offline {
            return Err(format!(
                "Cached git dependency '{}' at {} failed remote/revision verification",
                name,
                checkout_dir.display()
            ));
        }
        let _ = std::fs::remove_dir_all(&checkout_dir);
    }
    if offline {
        return Err(format!(
            "Git dependency '{}' ({}) not found in offline cache at {}",
            name,
            spec.canonical_source(),
            checkout_dir.display()
        ));
    }
    std::fs::create_dir_all(&git_cache_parent)
        .map_err(|e| format!("Failed to create git cache directory: {}", e))?;
    static GIT_STAGE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stage_dir = git_cache_parent.join(format!(
        ".clone-{}-{}-{}",
        name,
        std::process::id(),
        GIT_STAGE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&stage_dir);
    let mut cmd = hardened_git_command();
    cmd.arg("clone");
    if spec.rev.is_none() {
        cmd.args(["--depth", "1"]);
    }
    if let Some(tag) = &spec.tag {
        cmd.args(["--branch", tag]);
    } else if let Some(branch) = &spec.branch {
        cmd.args(["--branch", branch]);
    }
    cmd.arg("--").arg(&spec.url).arg(&stage_dir);
    let out = run_git_cmd(&mut cmd, "Failed to invoke git for", name)?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(format!(
            "git clone failed for '{}' ({}): {}",
            name,
            spec.url,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if let Some(rev) = &spec.rev {
        let mut co_cmd = hardened_git_command();
        co_cmd
            .current_dir(&stage_dir)
            .args(["checkout", "--quiet", "--detach", rev]);
        let co = run_git_cmd(&mut co_cmd, "Failed to invoke git checkout for", name)?;
        if !co.status.success() {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err(format!(
                "git checkout {} failed for '{}': {}",
                rev,
                name,
                String::from_utf8_lossy(&co.stderr).trim()
            ));
        }
    }
    if !verify_checkout(&stage_dir) {
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(format!(
            "Staged git checkout verification failed for '{}'",
            name
        ));
    }
    if let Err(e) = rename_git_stage(&stage_dir, &checkout_dir) {
        let _ = std::fs::remove_dir_all(&stage_dir);
        if verify_checkout(&checkout_dir) {
            return Ok(checkout_dir);
        }
        return Err(format!(
            "Failed to finalize git checkout for '{}': {}",
            name, e
        ));
    }
    Ok(checkout_dir)
}

#[cfg(test)]
thread_local! {
    static FORCE_GIT_RENAME_RACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn rename_git_stage(
    stage_dir: &std::path::Path,
    checkout_dir: &std::path::Path,
) -> std::io::Result<()> {
    #[cfg(test)]
    if FORCE_GIT_RENAME_RACE.with(|c| c.replace(false)) {
        // Simulate another process finishing the rename first
        let _ = std::fs::rename(stage_dir, checkout_dir);
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "simulated concurrent rename race",
        ));
    }
    std::fs::rename(stage_dir, checkout_dir)
}

fn fetch_package_validated(name: &str, version: &str, registry: &RegistryConfig) -> String {
    let download_url = build_download_url(&registry.download, name, version);
    println!(
        "Fetching {}@{} from public registry via {}",
        name, version, download_url
    );
    download_url
}

pub fn fetch_package(
    name: &str,
    version: &str,
    registry: &RegistryConfig,
) -> Result<String, String> {
    if is_bad_pkg_segment(name) || is_bad_pkg_segment(version) {
        return Err("Package name and version must be valid non-empty segments".to_string());
    }
    Ok(fetch_package_validated(name, version, registry))
}

pub fn build_download_url(download_base: &str, name: &str, version: &str) -> String {
    let base = download_base.trim_end_matches('/');
    format!("{}/{}/{}", base, name, version)
}

/// Legacy v1 lockfile compatibility digest (`fnv1a64:<16-hex>`).
pub fn compute_legacy_fnv1a64_checksum(name: &str, version: &str, source: &str) -> String {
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

/// IEP-008: Cryptographic SHA-256 package integrity digest (`sha256:<64-hex>`).
pub fn compute_package_checksum(name: &str, version: &str, source: &str) -> String {
    let mut hasher = crate::sha256::Sha256::new();
    hasher.update(name.as_bytes());
    hasher.update(b"@");
    hasher.update(version.as_bytes());
    hasher.update(b":");
    hasher.update(source.as_bytes());
    format!("sha256:{}", hasher.finalize_hex())
}

/// IEP-008: Cryptographic SHA-256 artifact payload digest (`sha256:<64-hex>`).
pub fn compute_artifact_checksum(bytes: &[u8]) -> String {
    let mut hasher = crate::sha256::Sha256::new();
    hasher.update(bytes);
    format!("sha256:{}", hasher.finalize_hex())
}

/// IEP-008: Verify that resolved and locked packages match 1:1 with matching versions and SHA-256 checksums.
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
    for name in locked.keys() {
        if !resolved.contains_key(name) {
            return Err(format!("Lockfile contains extraneous package '{}'", name));
        }
    }
    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::{build_download_url, resolve_dependencies_with_registry};
    use crate::manifest::{Dependency, RegistryConfig};
    use std::collections::{BTreeMap, HashMap};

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
        assert!(sum.starts_with("sha256:"));
        assert_eq!(sum.len(), 71);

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

    #[test]
    fn fetch_git_dependency_clones_local_repo_and_hits_offline_cache() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("izel_pm_git_test_{}", nanos));
        let repo = base.join("origin_repo");
        let cache = base.join("cache");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(
            repo.join("Izel.toml"),
            "[package]\nname = \"greeter\"\nversion = \"0.2.0\"\n",
        )
        .unwrap();
        let run_git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .current_dir(&repo)
                .args(args)
                .output()
                .expect("git should run");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@izel.dev"]);
        run_git(&["config", "user.name", "Izel Test"]);
        run_git(&["config", "commit.gpgsign", "false"]);
        run_git(&["config", "tag.gpgsign", "false"]);
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "init"]);
        run_git(&["tag", "v0.2.0"]);
        let rev = run_git(&["rev-parse", "HEAD"]);

        let spec = crate::manifest::GitDepSpec {
            url: format!("file://{}", repo.display()),
            tag: Some("v0.2.0".to_string()),
            branch: None,
            rev: None,
        };
        // Offline before cache fails
        assert!(super::fetch_git_dependency("greeter", &spec, &cache, true).is_err());
        // Online clone succeeds
        let dir = super::fetch_git_dependency("greeter", &spec, &cache, false).unwrap();
        assert!(dir.join("Izel.toml").is_file());
        // Offline after cache hits
        let dir2 = super::fetch_git_dependency("greeter", &spec, &cache, true).unwrap();
        assert_eq!(dir, dir2);

        // Rev checkout also works
        let rev_spec = crate::manifest::GitDepSpec {
            url: format!("file://{}", repo.display()),
            tag: None,
            branch: None,
            rev: Some(rev),
        };
        let dir_rev = super::fetch_git_dependency("greeter", &rev_spec, &cache, false).unwrap();
        assert!(dir_rev.join("Izel.toml").is_file());

        // Reject bad URL / bad name
        let bad_spec = crate::manifest::GitDepSpec {
            url: "--upload-pack=evil".to_string(),
            tag: None,
            branch: None,
            rev: None,
        };
        assert!(super::fetch_git_dependency("greeter", &bad_spec, &cache, false).is_err());
        assert!(super::fetch_git_dependency("../bad", &spec, &cache, false).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn resolve_git_edge_branches_and_cache_integration() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("izel_pm_git_edges_{}", nanos));
        let repo = base.join("origin_repo");
        let cache = base.join("cache");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(
            repo.join("Izel.toml"),
            "[package]\nname = \"edge\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let run_git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .current_dir(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success());
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@izel.dev"]);
        run_git(&["config", "user.name", "Izel Test"]);
        run_git(&["config", "commit.gpgsign", "false"]);
        run_git(&["config", "tag.gpgsign", "false"]);
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "init"]);

        // validate_git_url all branches
        assert!(super::validate_git_url("").is_err());
        assert!(super::validate_git_url("https://a b").is_err());
        assert!(super::validate_git_url("-bad").is_err());
        assert!(super::validate_git_url("ftp://unsupported.example/repo.git").is_err());
        assert!(super::validate_git_url("https://example.com/repo.git").is_ok());
        assert!(super::validate_git_url("http://example.com/repo.git").is_err());
        assert!(super::validate_git_url("ssh://git@example.com/repo.git").is_ok());
        assert!(super::validate_git_url("git@example.com:org/repo.git").is_ok());
        assert!(super::validate_git_url(&repo.to_string_lossy()).is_err());

        // branch clone + resolve_with_cache + resolve_dependencies_with_registry
        let branch_spec = crate::manifest::GitDepSpec {
            url: format!("file://{}", repo.display()),
            tag: None,
            branch: Some("main".to_string()),
            rev: None,
        };
        let mut deps = std::collections::HashMap::new();
        deps.insert(
            "edge".to_string(),
            crate::manifest::Dependency::Git(branch_spec.clone()),
        );
        deps.insert(
            "local".to_string(),
            crate::manifest::Dependency::Path("{ path = \".\" }".to_string()),
        );
        let reg_urls = super::resolve_dependencies_with_registry(
            &deps,
            &crate::manifest::RegistryConfig::default(),
        )
        .unwrap();
        assert_eq!(reg_urls.len(), 1);
        let cached_paths = super::resolve_with_cache(
            &deps,
            &crate::manifest::RegistryConfig::default(),
            &cache,
            false,
        )
        .unwrap();
        assert_eq!(cached_paths.len(), 1);

        // git clone failure (missing repo)
        let missing_spec = crate::manifest::GitDepSpec {
            url: format!("file://{}/does_not_exist", base.display()),
            tag: None,
            branch: None,
            rev: None,
        };
        assert!(super::fetch_git_dependency("missing", &missing_spec, &cache, false).is_err());

        // git checkout failure (bad rev)
        let bad_rev_spec = crate::manifest::GitDepSpec {
            url: format!("file://{}", repo.display()),
            tag: None,
            branch: None,
            rev: Some("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef".to_string()),
        };
        assert!(super::fetch_git_dependency("badrev", &bad_rev_spec, &cache, false).is_err());

        // create_dir_all failure (file blocking cache dir)
        let file_cache = base.join("file_not_dir");
        std::fs::write(&file_cache, "x").unwrap();
        assert!(super::fetch_git_dependency("edge2", &branch_spec, &file_cache, false).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn run_git_cmd_reports_spawn_error() {
        let mut cmd = std::process::Command::new("__nonexistent_izel_git_binary__");
        let err = super::run_git_cmd(&mut cmd, "Failed to invoke git for", "demo").unwrap_err();
        assert!(err.contains("Failed to invoke git for 'demo'"));
    }

    #[test]
    fn resolve_edge_branches_caret_and_bad_segments() {
        use super::SemVer;
        let reg = crate::RegistryConfig::default();
        let v100 = SemVer::parse("1.0.0").unwrap();
        let v010 = SemVer::parse("0.1.0").unwrap();
        let req020 = SemVer::parse("0.2.0").unwrap();
        let req001 = SemVer::parse("0.0.1").unwrap();
        assert!(!v100.satisfies_caret(req020));
        assert!(!v100.satisfies_caret(req001));
        assert!(!v010.satisfies_caret(req001));

        let cache = std::env::temp_dir().join("izel_resolve_bad_seg_cache");
        for bad in ["", r"a\b"] {
            let mut deps = std::collections::HashMap::new();
            deps.insert(
                bad.to_string(),
                crate::manifest::Dependency::Version("1.0.0".to_string()),
            );
            assert!(super::resolve_with_cache(&deps, &reg, &cache, true).is_err());
        }

        let spec = crate::manifest::GitDepSpec {
            url: "https://example.com/repo.git".to_string(),
            tag: None,
            branch: None,
            rev: None,
        };
        for bad in ["", "a/b", r"a\b"] {
            assert!(super::fetch_git_dependency(bad, &spec, &cache, true).is_err());
        }

        // Wave 5D-1: cover SemVer error/0.x/caret branches, resolve_dependency_graph, and resolve_with_cache cached/offline
        assert!(super::SemVer::parse("1.2.3.4").is_err());
        assert!(super::SemVer::parse("x.2.3").is_err());
        assert!(super::SemVer::parse("1.x.3").is_err());
        assert!(super::SemVer::parse("1.2.x").is_err());
        let v01 = super::SemVer::parse("0.1.2").unwrap();
        let v02 = super::SemVer::parse("0.2.0").unwrap();
        let v10 = super::SemVer::parse("1.0.0").unwrap();
        let v11 = super::SemVer::parse("1.1.0").unwrap();
        assert!(!v01.satisfies_caret(v02));
        assert!(v01.satisfies_caret(super::SemVer::parse("0.1.0").unwrap()));
        assert!(!v02.satisfies_caret(v01));
        assert!(v11.satisfies_caret(v10));

        let mut avail = std::collections::BTreeMap::new();
        avail.insert("a", vec!["1.0.0", "1.2.0"]);
        avail.insert("b", vec!["0.1.0", "0.1.5"]);
        let mut edges = std::collections::BTreeMap::new();
        edges.insert(("a", "1.2.0"), vec![("b", "0.1.0")]);
        let sel = super::resolve_dependency_graph(&[("a", "1.0.0")], &edges, &avail).unwrap();
        assert_eq!(sel.get("a").map(String::as_str), Some("1.2.0"));
        assert_eq!(sel.get("b").map(String::as_str), Some("0.1.5"));
        assert!(super::resolve_dependency_graph(&[("missing", "1.0.0")], &edges, &avail).is_err());
        assert!(super::resolve_dependency_graph(&[("a", "2.0.0")], &edges, &avail).is_err());

        // Cached .izpkg hit + offline miss in resolve_with_cache
        let _ = std::fs::create_dir_all(&cache);
        let cached_pkg = cache.join("cachedpkg-1.0.0.izpkg");
        std::fs::write(&cached_pkg, b"pkg").unwrap();
        let mut deps_ok = std::collections::HashMap::new();
        deps_ok.insert(
            "cachedpkg".to_string(),
            crate::manifest::Dependency::Version("1.0.0".to_string()),
        );
        let res_cached = super::resolve_with_cache(&deps_ok, &reg, &cache, true).unwrap();
        assert_eq!(res_cached.len(), 1);
        let mut deps_miss = std::collections::HashMap::new();
        deps_miss.insert(
            "uncached".to_string(),
            crate::manifest::Dependency::Version("1.0.0".to_string()),
        );
        assert!(super::resolve_with_cache(&deps_miss, &reg, &cache, true).is_err());
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn wave7_resolve_error_paths() {
        // L69 / L78: invalid semver requirement and invalid candidate semver
        let edges = std::collections::BTreeMap::new();
        let mut avail = std::collections::BTreeMap::new();
        avail.insert("a", vec!["bad-ver"]);
        assert!(super::resolve_dependency_graph(&[("a", "not-a-semver")], &edges, &avail).is_err());
        assert!(super::resolve_dependency_graph(&[("a", "1.0.0")], &edges, &avail).is_err());

        // L141: git dep offline with missing cache
        let cache = std::env::temp_dir().join(format!(
            "izel_res_w7_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut deps = std::collections::HashMap::new();
        deps.insert(
            "gdep".to_string(),
            crate::manifest::Dependency::Git(crate::manifest::GitDepSpec {
                url: "https://example.invalid/repo.git".to_string(),
                tag: None,
                branch: None,
                rev: Some("deadbeefcafe".to_string()),
            }),
        );
        assert!(
            super::resolve_with_cache(&deps, &RegistryConfig::default(), &cache, true).is_err()
        );
        // L131 F: offline=false on a missing registry cache entry
        let mut rdeps = std::collections::HashMap::new();
        rdeps.insert(
            "missing_pkg".to_string(),
            crate::manifest::Dependency::Version("1.0.0".to_string()),
        );
        let _ = super::resolve_with_cache(&rdeps, &RegistryConfig::default(), &cache, false);
        // Wave 11: hit L137 & L168 fetch_package Err
        let mut bad_deps = std::collections::HashMap::new();
        bad_deps.insert(
            String::new(),
            crate::manifest::Dependency::Version("1.0.0".to_string()),
        );
        assert!(
            super::resolve_with_cache(&bad_deps, &RegistryConfig::default(), &cache, false)
                .is_err()
        );
        assert!(
            super::resolve_dependencies_with_registry(&bad_deps, &RegistryConfig::default())
                .is_err()
        );

        // Wave 11: hit L276 (git clone spawn fail) & L291 (git checkout spawn fail)
        let repo_dir = cache.join("src_repo");
        std::fs::create_dir_all(&repo_dir).unwrap();
        let _ = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo_dir)
            .status();
        std::fs::write(repo_dir.join("a.txt"), "hi").unwrap();
        let _ = std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(&repo_dir)
            .status();
        let _ = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "init",
            ])
            .current_dir(&repo_dir)
            .status();
        let spec_rev = crate::manifest::GitDepSpec {
            url: format!("file://{}", repo_dir.display()),
            tag: None,
            branch: None,
            rev: Some("0123456789abcdef".to_string()),
        };
        super::FORCE_GIT_CMD_FAIL.with(|c| c.set(1));
        assert!(super::fetch_git_dependency("g1", &spec_rev, &cache, false).is_err());
        super::FORCE_GIT_CMD_FAIL.with(|c| c.set(2));
        assert!(super::fetch_git_dependency("g2", &spec_rev, &cache, false).is_err());

        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn test_w11d_fetch_package_empty_checks() {
        let reg = crate::manifest::RegistryConfig::default();
        assert!(super::fetch_package("", "1.0.0", &reg).is_err());
        assert!(super::fetch_package("pkg", "", &reg).is_err());
        assert!(super::fetch_package("pkg", "1.0.0", &reg).is_ok());
    }

    #[test]
    fn test_validate_git_ref_rejects_option_injection_and_bad_refs() {
        assert!(super::validate_git_ref("tag", "v0.31.0").is_ok());
        assert!(super::validate_git_ref("branch", "main").is_ok());
        assert!(super::validate_git_ref("rev", "0123456789abcdef").is_ok());
        assert!(super::validate_git_ref("rev", "abc").is_err());
        assert!(super::validate_git_ref("rev", &"a".repeat(65)).is_err());
        assert!(super::validate_git_ref("rev", "dead").is_err());
        assert!(super::validate_git_ref("rev", "deadbeefcafe").is_ok());
        assert!(super::validate_git_ref("rev", &"a".repeat(64)).is_ok());
        assert!(super::validate_git_ref("tag", "").is_err());
        assert!(super::validate_git_ref("branch", "--upload-pack=sh").is_err());
        assert!(super::validate_git_ref("rev", "HEAD..main").is_err());
        assert!(super::validate_git_ref("tag", "v1 0").is_err());
        assert!(super::validate_git_ref("tag", "v1\n0").is_err());
        assert!(super::validate_git_ref("tag", "/leading").is_err());
        assert!(super::validate_git_ref("tag", "trailing/").is_err());
        assert!(super::validate_git_ref("tag", ".leading").is_err());
        assert!(super::validate_git_ref("tag", "trailing.").is_err());
        assert!(super::validate_git_ref("tag", "refs/heads/main.lock").is_err());
        assert!(super::validate_git_ref("branch", "a//b").is_err());
        assert!(super::validate_git_ref("branch", "main@{1}").is_err());
        assert!(super::validate_git_ref("branch", "a/.b").is_err());
        assert!(super::validate_git_ref("branch", "a./b").is_err());
        assert!(super::validate_git_ref("branch", "a.lock/b").is_err());
        assert!(super::validate_git_ref("rev", "not-hex-sha").is_err());

        let tmp = std::env::temp_dir().join("izel_git_ref_inject_test");
        let bad_tag = crate::manifest::GitDepSpec {
            url: "https://example.com/repo.git".to_string(),
            tag: Some("--upload-pack=evil".to_string()),
            branch: None,
            rev: None,
        };
        assert!(super::fetch_git_dependency("evil", &bad_tag, &tmp, true).is_err());
        let bad_branch = crate::manifest::GitDepSpec {
            url: "https://example.com/repo.git".to_string(),
            tag: None,
            branch: Some("-b".to_string()),
            rev: None,
        };
        assert!(super::fetch_git_dependency("evil", &bad_branch, &tmp, true).is_err());
        let bad_rev = crate::manifest::GitDepSpec {
            url: "https://example.com/repo.git".to_string(),
            tag: None,
            branch: None,
            rev: Some("-x".to_string()),
        };
        assert!(super::fetch_git_dependency("evil", &bad_rev, &tmp, true).is_err());
    }

    #[test]
    fn semver_parse_rejects_leading_zeros_plus_and_double_caret() {
        assert!(super::SemVer::parse("01.2.3").is_err());
        assert!(super::SemVer::parse("+1.2.3").is_err());
        assert!(super::SemVer::parse("^^1.2.3").is_err());
        assert!(super::SemVer::parse("1..2").is_err());
        assert!(super::SemVer::parse("0.0.1").is_ok());
        assert!(super::SemVer::parse("^10.2.3").is_ok());
    }

    #[test]
    fn resolve_rejects_dot_segment_and_symlinked_cache_entry() {
        let mut deps = std::collections::HashMap::new();
        deps.insert(
            ".".to_string(),
            crate::manifest::Dependency::Version("1.0.0".to_string()),
        );
        let tmp = std::env::temp_dir().join(format!("izel_pm_dot_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let reg = super::RegistryConfig::default();
        assert!(super::resolve_with_cache(&deps, &reg, &tmp, true).is_err());

        // Partial checkout_dir without .git must not be treated as a valid offline git cache
        let git_spec = crate::manifest::GitDepSpec {
            url: "https://example.com/partial.git".to_string(),
            tag: None,
            branch: None,
            rev: None,
        };
        let partial_dir = super::git_cache_checkout_dir(&tmp, "partial", &git_spec);
        std::fs::create_dir_all(&partial_dir).unwrap();
        assert!(super::fetch_git_dependency("partial", &git_spec, &tmp, true).is_err());
        assert!(super::fetch_git_dependency(".", &git_spec, &tmp, true).is_err());

        #[cfg(unix)]
        {
            let real_cache = tmp.join("real_cache");
            let sym_cache = tmp.join("sym_cache");
            std::fs::create_dir_all(&real_cache).unwrap();
            std::os::unix::fs::symlink(&real_cache, &sym_cache).unwrap();
            assert!(super::fetch_git_dependency("partial", &git_spec, &sym_cache, true).is_err());
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v0550_bad_pkg_segments_and_symlinked_git_subdir() {
        for bad in ["a#b", "a%2f", "a&b", "a:b"] {
            assert!(super::is_bad_pkg_segment(bad));
        }
        #[cfg(unix)]
        {
            let base =
                std::env::temp_dir().join(format!("izel_v0550_git_sub_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let real = base.join("real");
            let cache = base.join("cache");
            std::fs::create_dir_all(&real).unwrap();
            std::fs::create_dir_all(&cache).unwrap();
            std::os::unix::fs::symlink(&real, cache.join("git")).unwrap();
            let spec = super::GitDepSpec {
                url: "https://example.com/repo.git".to_string(),
                branch: None,
                tag: None,
                rev: None,
            };
            let err = super::fetch_git_dependency("foo", &spec, &cache, false).unwrap_err();
            assert!(err.contains("symlinked git cache directory"));
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_v0560_symlinked_git_cache_rejected_on_cache_hit() {
        let base = std::env::temp_dir().join(format!("izel_v0560_git_hit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let real = base.join("real");
        let cache = base.join("cache");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        std::os::unix::fs::symlink(&real, cache.join("git")).unwrap();
        let spec = super::GitDepSpec {
            url: "https://example.com/repo.git".to_string(),
            branch: None,
            tag: None,
            rev: None,
        };
        let checkout = super::git_cache_checkout_dir(&cache, "foo", &spec);
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        let err = super::fetch_git_dependency("foo", &spec, &cache, true).unwrap_err();
        assert!(err.contains("symlinked git cache directory"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v0570_git_dep_rejects_conflicting_tag_and_branch() {
        let dir = std::env::temp_dir().join(format!("izel_v0570_git_tb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let spec = crate::manifest::GitDepSpec {
            url: "https://example.com/repo.git".to_string(),
            tag: Some("v1.0.0".to_string()),
            branch: Some("main".to_string()),
            rev: None,
        };
        let err = super::fetch_git_dependency("conflict", &spec, &dir, true).unwrap_err();
        assert!(err.contains("can specify at most one of 'tag', 'branch', or 'rev'"));
        let err_tag_rev = super::fetch_git_dependency(
            "demo",
            &crate::manifest::GitDepSpec {
                url: "https://example.com/demo.git".to_string(),
                tag: Some("v1.0.0".to_string()),
                branch: None,
                rev: Some("deadbeefcafe".to_string()),
            },
            &dir,
            true,
        )
        .unwrap_err();
        assert!(err_tag_rev.contains("can specify at most one of 'tag', 'branch', or 'rev'"));
        let err_branch_rev = super::fetch_git_dependency(
            "demo",
            &crate::manifest::GitDepSpec {
                url: "https://example.com/demo.git".to_string(),
                tag: None,
                branch: Some("main".to_string()),
                rev: Some("deadbeefcafe".to_string()),
            },
            &dir,
            true,
        )
        .unwrap_err();
        assert!(err_branch_rev.contains("can specify at most one of 'tag', 'branch', or 'rev'"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0650_resolve_dependency_graph_origin_scoped_constraints() {
        let mut available: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        available.insert("a", vec!["1.0.0", "1.2.0"]);
        available.insert("b", vec!["1.0.0"]);
        available.insert("c", vec!["2.0.0"]);
        let mut edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
        edges.insert(("a", "1.2.0"), vec![("c", "^2.0.0")]);
        edges.insert(("b", "1.0.0"), vec![("a", "^1.0.0")]);
        let res = super::resolve_dependency_graph(
            &[("a", "^1.2.0"), ("b", "^1.0.0")],
            &edges,
            &available,
        )
        .unwrap();
        assert_eq!(res.get("a").map(String::as_str), Some("1.2.0"));
        assert_eq!(res.get("c").map(String::as_str), Some("2.0.0"));
    }

    #[test]
    fn test_v0660_resolve_prunes_transitive_orphans_on_version_switch() {
        // Also exercise diamond resolution through resolve_dependency_graph.
        let available: BTreeMap<&str, Vec<&str>> = BTreeMap::from([
            ("a", vec!["1.0.0"]),
            ("b", vec!["1.0.0"]),
            ("shared", vec!["1.0.0", "1.2.0"]),
        ]);
        let edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::from([
            (("a", "1.0.0"), vec![("shared", "^1.0.0")]),
            (("b", "1.0.0"), vec![("shared", "^1.2.0")]),
        ]);
        let resolved = super::resolve_dependency_graph(
            &[("a", "^1.0.0"), ("b", "^1.0.0")],
            &edges,
            &available,
        )
        .unwrap();
        assert_eq!(resolved.get("shared").map(String::as_str), Some("1.2.0"));
    }

    #[test]
    fn test_v0680_resolve_deduplicates_dense_and_duplicate_edges() {
        let mut available = BTreeMap::new();
        available.insert("a", vec!["1.0.0"]);
        available.insert("b", vec!["1.0.0"]);
        let edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> =
            BTreeMap::from([(("a", "1.0.0"), vec![("b", "^1.0.0"), ("b", "^1.0.0")])]);
        let root_deps: Vec<(&str, &str)> = vec![("a", "^1.0.0"); 130];
        let resolved = super::resolve_dependency_graph(&root_deps, &edges, &available).unwrap();
        assert_eq!(resolved.get("a").map(String::as_str), Some("1.0.0"));
        assert_eq!(resolved.get("b").map(String::as_str), Some("1.0.0"));
    }

    #[test]
    fn test_v0700_stale_queue_and_duplicate_root_constraints_and_file_url() {
        let mut avail: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        avail.insert("x", vec!["1.0.0"]);
        avail.insert("y", vec!["1.0.0"]);
        avail.insert("a", vec!["1.0.0", "1.2.0", "2.0.0"]);
        avail.insert("old_dep", vec!["1.0.0"]);
        let mut edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
        edges.insert(("x", "1.0.0"), vec![("a", "^1.0.0")]);
        edges.insert(("y", "1.0.0"), vec![("a", "^1.2.0")]);
        edges.insert(("a", "1.0.0"), vec![("old_dep", "^1.0.0")]);
        // BFS: x queues (x,a,^1.0.0), y queues (y,a,^1.2.0); a=1.0.0 queues (a,1.0.0,old_dep) before y upgrades a to 1.2.0
        let mut avail_stale = avail.clone();
        avail_stale.insert("a", vec!["1.0.0", "1.2.0"]);
        let stale_res = super::resolve_dependency_graph(
            &[("x", "^1.0.0"), ("y", "^1.0.0")],
            &edges,
            &avail_stale,
        )
        .unwrap();
        assert_eq!(stale_res.get("a").map(String::as_str), Some("1.2.0"));
        assert!(!stale_res.contains_key("old_dep"));
        // Duplicate incompatible constraints from root must conflict
        let dup_res =
            super::resolve_dependency_graph(&[("a", "^1.0.0"), ("a", "^2.0.0")], &edges, &avail);
        assert!(dup_res.is_err());
        // Regular file is rejected by validate_git_url
        let fpath = std::env::temp_dir().join(format!("izel_pm_file_{}.txt", std::process::id()));
        let _ = std::fs::write(&fpath, "hi");
        assert!(super::validate_git_url(fpath.to_str().unwrap()).is_err());
        let _ = std::fs::remove_file(&fpath);
    }

    #[test]
    fn test_v0720_backtracking_resolves_diamond_conflict() {
        let mut available = BTreeMap::new();
        available.insert("a", vec!["1.0.0", "1.1.0"]);
        available.insert("b", vec!["1.0.0", "2.0.0"]);
        let mut edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
        edges.insert(("a", "1.1.0"), vec![("b", "2.0.0")]);
        edges.insert(("a", "1.0.0"), vec![("b", "1.0.0")]);
        let res =
            super::resolve_dependency_graph(&[("a", "1.0.0"), ("b", "1.0.0")], &edges, &available)
                .expect("backtracking should downgrade a from 1.1.0 to 1.0.0");
        assert_eq!(res.get("a").map(String::as_str), Some("1.0.0"));
        assert_eq!(res.get("b").map(String::as_str), Some("1.0.0"));

        // Invalid semver in transitive dependency propagates cleanly through recursive backtracking
        let mut bad_edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
        bad_edges.insert(("a", "2.0.0"), vec![("b", "1.0.0")]);
        bad_edges.insert(("b", "1.0.0"), vec![("c", "not-a-semver")]);
        let mut bad_avail = BTreeMap::new();
        bad_avail.insert("a", vec!["2.0.0"]);
        bad_avail.insert("b", vec!["1.0.0"]);
        let err = super::resolve_dependency_graph(&[("a", "^2.0.0")], &bad_edges, &bad_avail)
            .unwrap_err();
        assert!(err.contains("Invalid semver"), "got: {err}");
    }

    #[test]
    fn v0740_empty_candidates_classify_as_missing_pkg() {
        let mut avail = BTreeMap::new();
        avail.insert("empty_pkg", Vec::<&str>::new());
        let edges = BTreeMap::new();
        let err =
            super::resolve_dependency_graph(&[("empty_pkg", "1.0.0")], &edges, &avail).unwrap_err();
        assert!(err.contains("not found in registry"), "err: {err}");
    }

    #[test]
    fn test_v0770_sha256_checksum_extraneous_lock_and_backtrack_budget() {
        let sum =
            super::compute_package_checksum("izel-math", "1.0.0", "https://registry.izel-lang.org");
        assert!(sum.starts_with("sha256:") && sum.len() == 71, "sum={sum}");
        let art = super::compute_artifact_checksum(b"payload-bytes");
        assert!(art.starts_with("sha256:") && art.len() == 71, "art={art}");

        let mut resolved = BTreeMap::new();
        resolved.insert("izel-math".to_string(), "1.0.0".to_string());
        let mut locked = BTreeMap::new();
        locked.insert("izel-math".to_string(), ("1.0.0".to_string(), sum));
        locked.insert(
            "rogue-pkg".to_string(),
            ("9.9.9".to_string(), "sha256:0000".to_string()),
        );
        let err =
            super::verify_lockfile_integrity(&resolved, &locked, "https://registry.izel-lang.org")
                .unwrap_err();
        assert!(err.contains("extraneous package 'rogue-pkg'"), "err={err}");

        // Backtrack step budget exhaustion
        let mut avail = BTreeMap::new();
        avail.insert("a", vec!["1.0.0", "1.1.0"]);
        let edges = BTreeMap::new();
        let budget_err =
            super::resolve_dependency_graph_with_budget(&[("a", "1.0.0")], &edges, &avail, 0)
                .unwrap_err();
        assert!(
            budget_err.contains("backtrack step budget"),
            "err={budget_err}"
        );

        // Memoized failed state hits cache when re-entering identical conflicting subproblem
        let mut m_avail = BTreeMap::new();
        m_avail.insert("a", vec!["1.0.0", "1.1.0"]);
        m_avail.insert("b", vec!["1.0.0", "1.1.0"]);
        m_avail.insert("c", vec!["1.0.0"]);
        let mut m_edges: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
        m_edges.insert(("a", "1.1.0"), vec![("c", "2.0.0")]);
        m_edges.insert(("a", "1.0.0"), vec![("c", "2.0.0")]);
        m_edges.insert(("b", "1.1.0"), vec![("a", "1.0.0")]);
        m_edges.insert(("b", "1.0.0"), vec![("a", "1.0.0")]);
        // Without memoization this requires 5 steps (b, a, c, a, c); with memoization it takes only 3 steps.
        let memo_err =
            super::resolve_dependency_graph_with_budget(&[("b", "1.0.0")], &m_edges, &m_avail, 4)
                .unwrap_err();
        assert!(memo_err.contains("Version conflict"), "err={memo_err}");
    }

    #[test]
    fn test_v0980_git_rename_race_recovery_and_tag_verify() {
        let base = std::env::temp_dir().join(format!("izel_v0980_git_race_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let repo_dir = base.join("repo");
        let cache = base.join("cache");
        std::fs::create_dir_all(&repo_dir).unwrap();
        let run = |args: &[&str]| {
            let st = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo_dir)
                .status()
                .unwrap();
            assert!(st.success(), "git {:?} failed", args);
        };
        run(&["init", "-q"]);
        std::fs::write(
            repo_dir.join("Izel.toml"),
            "[package]\nname = \"r\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        run(&["add", "."]);
        run(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "init",
        ]);
        run(&["-c", "tag.gpgSign=false", "tag", "v1.0.0"]);
        let url = format!("file://{}", repo_dir.display());
        let spec_tag = crate::manifest::GitDepSpec {
            url,
            tag: Some("v1.0.0".to_string()),
            branch: None,
            rev: None,
        };
        super::FORCE_GIT_RENAME_RACE.with(|c| c.set(true));
        let co = super::fetch_git_dependency("r", &spec_tag, &cache, false).unwrap();
        assert!(co.join(".git").is_dir());
        // Offline cache hit verifies tag HEAD
        let co2 = super::fetch_git_dependency("r", &spec_tag, &cache, true).unwrap();
        assert_eq!(co, co2);
        // Default branch (rev/tag/branch all None) exercises verify_checkout `None => true`.
        let spec_def = crate::manifest::GitDepSpec {
            url: spec_tag.url.clone(),
            tag: None,
            branch: None,
            rev: None,
        };
        let d1 = super::fetch_git_dependency("r_def", &spec_def, &cache, false).unwrap();
        let d2 = super::fetch_git_dependency("r_def", &spec_def, &cache, true).unwrap();
        assert_eq!(d1, d2);
        // Corrupt cached HEAD exercises verify_checkout `_ => false`.
        let _ = std::fs::remove_file(d1.join(".git").join("HEAD"));
        let err = super::fetch_git_dependency("r_def", &spec_def, &cache, true)
            .expect_err("corrupt HEAD should fail offline verification");
        assert!(err.contains("verification"), "unexpected err: {err}");
        // Place a regular file at the checkout_dir path so rename_git_stage fails and
        // verify_checkout evaluates symlink_metadata(dir).is_ok_and(|m| m.is_dir()) == false.
        let _ = std::fs::remove_dir_all(&d1);
        std::fs::write(&d1, b"not a directory").unwrap();
        let err2 = super::fetch_git_dependency("r_def", &spec_def, &cache, false)
            .expect_err("rename over regular file should fail");
        assert!(
            err2.contains("Failed to finalize git checkout"),
            "unexpected err2: {err2}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v0970_git_cache_rev_verification_and_rename_err() {
        let base =
            std::env::temp_dir().join(format!("izel_v0970_git_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let repo_dir = base.join("repo");
        let cache = base.join("cache");
        std::fs::create_dir_all(&repo_dir).unwrap();
        let run = |args: &[&str]| {
            let st = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo_dir)
                .status()
                .unwrap();
            assert!(st.success(), "git {:?} failed", args);
        };
        run(&["init", "-q"]);
        std::fs::write(
            repo_dir.join("Izel.toml"),
            "[package]\nname = \"g\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        run(&["add", "."]);
        run(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "init",
        ]);
        let head_out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&repo_dir)
            .output()
            .unwrap();
        let full_rev = String::from_utf8_lossy(&head_out.stdout).trim().to_string();
        let short_rev = full_rev[..12].to_string();
        let url = format!("file://{}", repo_dir.display());

        // 1. Fresh clone with exact rev, then cached hit with exact rev and short prefix rev
        let spec_full = crate::manifest::GitDepSpec {
            url: url.clone(),
            tag: None,
            branch: None,
            rev: Some(full_rev.clone()),
        };
        let co1 = super::fetch_git_dependency("g", &spec_full, &cache, false).unwrap();
        let co2 = super::fetch_git_dependency("g", &spec_full, &cache, true).unwrap();
        assert_eq!(co1, co2);

        let spec_short = crate::manifest::GitDepSpec {
            url: url.clone(),
            tag: None,
            branch: None,
            rev: Some(short_rev),
        };
        let _ = super::fetch_git_dependency("g", &spec_short, &cache, false).unwrap();
        let _ = super::fetch_git_dependency("g", &spec_short, &cache, true).unwrap();

        // 2. Tamper cached checkout remote URL -> offline fails, online re-clones
        let st = std::process::Command::new("git")
            .args([
                "-C",
                co1.to_str().unwrap(),
                "remote",
                "set-url",
                "origin",
                "https://evil.example/repo.git",
            ])
            .status()
            .unwrap();
        assert!(st.success());
        assert!(super::fetch_git_dependency("g", &spec_full, &cache, true).is_err());
        let co3 = super::fetch_git_dependency("g", &spec_full, &cache, false).unwrap();
        assert_eq!(co3, co1);

        // 2b. Advance cached HEAD so remote_ok == true but rev_ok == false -> offline fails, online re-clones
        let st2 = std::process::Command::new("git")
            .args([
                "-C",
                co1.to_str().unwrap(),
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "drift",
            ])
            .status()
            .unwrap();
        assert!(st2.success());
        assert!(super::fetch_git_dependency("g", &spec_full, &cache, true).is_err());
        let co4 = super::fetch_git_dependency("g", &spec_full, &cache, false).unwrap();
        assert_eq!(co4, co1);

        // 3. Pre-create non-empty checkout_dir without .git so rename(&stage_dir, &checkout_dir) fails
        let spec_block = crate::manifest::GitDepSpec {
            url,
            tag: None,
            branch: None,
            rev: None,
        };
        let blocked_dir = super::git_cache_checkout_dir(&cache, "gblk", &spec_block);
        std::fs::create_dir_all(&blocked_dir).unwrap();
        std::fs::write(blocked_dir.join("keep"), b"nonempty").unwrap();
        let err = super::fetch_git_dependency("gblk", &spec_block, &cache, false).unwrap_err();
        assert!(
            err.contains("Failed to finalize git checkout"),
            "got: {err}"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v01010_git_tag_rejects_branch_spoofing_and_verifies_stage() {
        let base =
            std::env::temp_dir().join(format!("izel_pm_v01010_tag_spoof_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let repo = base.join("repo");
        let cache = base.join("cache");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&cache).unwrap();

        let run_git = |args: &[&str]| {
            let st = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .status()
                .unwrap();
            assert!(st.success(), "git {:?} failed", args);
        };
        run_git(&["init", "-b", "main"]);
        std::fs::write(repo.join("Izel.toml"), "[package]\nname = \"spoof\"\n").unwrap();
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "init"]);
        run_git(&["branch", "v1.0.0"]);

        // Requesting tag = "v1.0.0" when only a branch "v1.0.0" exists must fail staged verification
        let spoof_spec = crate::manifest::GitDepSpec {
            url: format!("file://{}", repo.display()),
            tag: Some("v1.0.0".to_string()),
            branch: None,
            rev: None,
        };
        let err = super::fetch_git_dependency("spoof", &spoof_spec, &cache, false).unwrap_err();
        assert!(
            err.contains("Staged git checkout verification failed"),
            "got: {err}"
        );

        // Requesting branch = "main" succeeds and hits refs/heads/main^{commit}
        let branch_spec = crate::manifest::GitDepSpec {
            url: format!("file://{}", repo.display()),
            tag: None,
            branch: Some("main".to_string()),
            rev: None,
        };
        let ok_dir = super::fetch_git_dependency("okbranch", &branch_spec, &cache, false).unwrap();
        assert!(ok_dir.join("Izel.toml").exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v01030_hardened_git_command_env_and_args() {
        let cmd = super::hardened_git_command();
        let envs: std::collections::HashMap<_, _> = cmd.get_envs().collect();
        for var in super::SCRUBBED_GIT_ENV_VARS {
            assert_eq!(
                envs.get(std::ffi::OsStr::new(var)),
                Some(&None),
                "expected {var} to be removed"
            );
        }
        assert_eq!(
            envs.get(std::ffi::OsStr::new("GIT_CONFIG_GLOBAL")),
            Some(&Some(std::ffi::OsStr::new("/dev/null")))
        );
        assert_eq!(
            envs.get(std::ffi::OsStr::new("GIT_ATTR_NOSYSTEM")),
            Some(&Some(std::ffi::OsStr::new("1")))
        );
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
        assert!(args.iter().any(|a| a == "transfer.fsckObjects=true"));
        assert!(args.iter().any(|a| a == "fetch.fsckObjects=true"));
    }
}
