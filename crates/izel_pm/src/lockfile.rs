//! Deterministic SHA-256 `Izel.lock` generation, parsing, rendering, and verification.

use crate::manifest::{extract_path_from_dep, parse_manifest, Dependency, GitDepSpec, Manifest};
use crate::sha256::{sha256_directory, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Current lockfile format version (v2 uses FIPS 180-4 `sha256:` digests).
pub const LOCKFILE_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    pub source: Option<String>,
    pub checksum: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lockfile {
    pub version: u32,
    pub packages: Vec<LockedPackage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockfileVerificationReport {
    pub verified_packages: usize,
    pub lockfile_version: u32,
}

/// Compute a deterministic SHA-256 checksum for a registry package.
///
/// If `cached_archive` exists on disk, the actual archive bytes are hashed alongside
/// the package metadata (`name@version` and `source`). Otherwise the canonical
/// registry descriptor is hashed deterministically.
pub fn compute_registry_sha256(
    name: &str,
    version: &str,
    source: &str,
    cached_archive: Option<&Path>,
) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(b"izel-registry-v2\0");
    hasher.update(name.as_bytes());
    hasher.update(b"@");
    hasher.update(version.as_bytes());
    hasher.update(b"\0");
    hasher.update(source.as_bytes());
    if let Some(archive_path) = cached_archive {
        if archive_path.is_file() {
            let bytes = fs::read(archive_path).map_err(|e| {
                format!(
                    "failed to read cached archive {}: {}",
                    archive_path.display(),
                    e
                )
            })?;
            hasher.update(b"\0archive\0");
            hasher.update(&(bytes.len() as u64).to_be_bytes());
            hasher.update(b"\0");
            hasher.update(&bytes);
        }
    }
    Ok(format!("sha256:{}", hasher.finalize_hex()))
}

/// Compute a deterministic SHA-256 checksum for a Git dependency descriptor.
pub fn compute_git_sha256(name: &str, version: &str, source: &str) -> String {
    compute_git_sha256_with_dir(name, version, source, None).unwrap_or_default()
}

/// Compute a deterministic SHA-256 checksum for a Git dependency, hashing the
/// checked-out directory tree contents when `checkout_dir` is present on disk.
pub fn compute_git_sha256_with_dir(
    name: &str,
    version: &str,
    source: &str,
    checkout_dir: Option<&Path>,
) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(b"izel-git-v2\0");
    hasher.update(name.as_bytes());
    hasher.update(b"@");
    hasher.update(version.as_bytes());
    hasher.update(b"\0");
    hasher.update(source.as_bytes());
    if let Some(dir) = checkout_dir {
        if dir.is_dir() {
            let tree_hash = sha256_directory(dir)?;
            hasher.update(b"\0tree\0");
            hasher.update(tree_hash.as_bytes());
        }
    }
    Ok(format!("sha256:{}", hasher.finalize_hex()))
}

fn is_valid_git_ref_label(version: &str) -> bool {
    if version == "HEAD" {
        return true;
    }
    let Some((kind, value)) = version.split_once('=') else {
        return false;
    };
    matches!(kind, "tag" | "branch" | "rev")
        && crate::resolve::validate_git_ref(kind, value).is_ok()
}

pub fn resolve_cached_git_dir(
    cache_dir: Option<&Path>,
    name: &str,
    source: &str,
    version: &str,
) -> Option<PathBuf> {
    let dir = cache_dir?;
    if crate::resolve::is_bad_pkg_segment(name) || !is_valid_git_ref_label(version) {
        return None;
    }
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
        || !fs::symlink_metadata(dir.join("git")).is_ok_and(|m| m.is_dir())
    {
        return None;
    }
    let expected_url = source
        .strip_prefix("git+")
        .unwrap_or(source)
        .split('#')
        .next()
        .unwrap_or("");
    let verify_git_checkout = |candidate: &Path, require_git: bool| -> bool {
        if !fs::symlink_metadata(candidate).is_ok_and(|m| m.is_dir()) {
            return false;
        }
        let git_dir = candidate.join(".git");
        match fs::symlink_metadata(&git_dir) {
            Ok(m) if m.is_dir() => {
                let cfg = git_dir.join("config");
                let Ok(text) = read_regular_file_nofollow(&cfg) else {
                    return false;
                };
                parse_git_origin_url(&text).as_deref() == Some(expected_url)
            }
            Ok(_) => false,
            Err(_) => !require_git,
        }
    };
    let canonical = crate::resolve::git_cache_dir_for_source(dir, name, source);
    if verify_git_checkout(&canonical, false) {
        return Some(canonical);
    }
    if crate::resolve::is_bad_pkg_segment(version) {
        return None;
    }
    let safe_ver = version.replace([':', '='], "-");
    let legacy = dir.join("git").join(format!("{}-{}", name, safe_ver));
    if verify_git_checkout(&legacy, true) {
        Some(legacy)
    } else {
        None
    }
}

const MAX_GIT_CONFIG_BYTES: u64 = 1024 * 1024;

fn read_regular_file_nofollow(path: &Path) -> std::io::Result<String> {
    #[cfg(all(not(unix), not(windows)))]
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NOFOLLOW | O_NONBLOCK prevents TOCTOU symlink substitution and FIFO blocking
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts.open(path)?;
    let is_regular = file
        .metadata()
        .map(|meta| {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    return false;
                }
            }
            meta.file_type().is_file()
        })
        .unwrap_or(false);
    if !is_regular {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(file, MAX_GIT_CONFIG_BYTES + 1),
        &mut text,
    )?;
    if text.len() as u64 > MAX_GIT_CONFIG_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "git config exceeds maximum allowed size",
        ));
    }
    Ok(text)
}

fn strip_git_config_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
        } else if ch == '"' {
            in_quotes = !in_quotes;
        } else if !in_quotes && (ch == '#' || ch == ';') {
            return &line[..idx];
        }
    }
    line
}

fn is_remote_origin_section(header: &str) -> bool {
    let Some(inner) = header
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map(str::trim)
    else {
        return false;
    };
    let Some(first_quote) = inner.find('"') else {
        return false;
    };
    let section = inner[..first_quote].trim();
    let rest = &inner[first_quote..];
    section.eq_ignore_ascii_case("remote") && rest == r#""origin""#
}

fn unescape_git_config_value(val: &str) -> String {
    let mut out = String::with_capacity(val.len());
    let mut chars = val.chars();
    let mut in_quotes = false;
    while let Some(ch) = chars.next() {
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if ch == '\\' && in_quotes {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('b') => out.push('\x08'),
                Some(esc) => out.push(esc),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_git_origin_url(text: &str) -> Option<String> {
    let mut in_origin = false;
    let mut effective_url: Option<String> = None;
    for raw in text.lines() {
        let line = strip_git_config_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_origin = is_remote_origin_section(line);
            continue;
        }
        if in_origin {
            if let Some((key, val)) = line.split_once('=') {
                if key.trim().eq_ignore_ascii_case("url") {
                    effective_url = Some(unescape_git_config_value(val.trim()));
                }
            }
        }
    }
    effective_url
}

fn git_dep_version(spec: &GitDepSpec) -> String {
    spec.ref_label()
}

fn resolve_cached_archive(cache_dir: Option<&Path>, name: &str, version: &str) -> Option<PathBuf> {
    let dir = cache_dir?;
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    if crate::resolve::is_bad_pkg_segment(name) || crate::resolve::is_bad_pkg_segment(version) {
        return None;
    }
    let path = dir.join(format!("{}-{}.izpkg", name, version));
    if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
        Some(path)
    } else {
        None
    }
}

fn parse_quoted(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let rem = chars.as_str().trim_start();
            return if rem.is_empty() || rem.starts_with('#') {
                Some(out)
            } else {
                None
            };
        }
        if c == '\\' {
            let esc = chars.next()?;
            if esc == 'u' {
                let mut hex = String::with_capacity(4);
                for _ in 0..4 {
                    hex.push(chars.next()?);
                }
                let code = u32::from_str_radix(&hex, 16).ok()?;
                out.push(char::from_u32(code)?);
            } else {
                out.push(match esc {
                    '"' => '"',
                    '\\' => '\\',
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    _ => return None,
                });
            }
        } else {
            out.push(c);
        }
    }
    None
}

/// Parse an `Izel.lock` file into a structured [`Lockfile`].
pub fn parse_lockfile(content: &str) -> Result<Lockfile, String> {
    let mut version = 1u32;
    let mut packages: Vec<LockedPackage> = Vec::new();
    let mut current: Option<LockedPackage> = None;
    let mut seen_section = false;
    let mut seen_version = false;
    let mut seen_pkg_keys: [bool; 4] = [false; 4];
    let mut seen_pkgs: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let header = line.split('#').next().unwrap_or("").trim();
        if header == "[[package]]" {
            seen_section = true;
            if let Some(entry) = current.take() {
                if entry.name.is_empty() || entry.version.is_empty() {
                    return Err(
                        "[[package]] entry in Izel.lock requires non-empty name and version"
                            .to_string(),
                    );
                }
                if !seen_pkgs.insert((entry.name.clone(), entry.version.clone())) {
                    return Err(format!(
                        "duplicate [[package]] entry '{}@{}' in Izel.lock",
                        entry.name, entry.version
                    ));
                }
                packages.push(entry);
            }
            seen_pkg_keys = [false; 4];
            current = Some(LockedPackage {
                name: String::new(),
                version: String::new(),
                source: None,
                checksum: None,
            });
            continue;
        }
        if line.starts_with('[') {
            return Err(format!("unknown section '{}' in Izel.lock", line));
        }
        if let Some((key, val)) = line.split_once('=') {
            let key = key.trim();
            if !seen_section && key == "version" {
                if seen_version {
                    return Err("duplicate top-level 'version' in Izel.lock".to_string());
                }
                seen_version = true;
                let raw_ver = val.split('#').next().unwrap_or(val).trim();
                version = raw_ver
                    .parse::<u32>()
                    .map_err(|_| format!("invalid Izel.lock version: '{}'", raw_ver))?;
                if version != 1 && version != 2 {
                    return Err(format!("unsupported Izel.lock version: {}", version));
                }
                continue;
            }
            let Some(entry) = current.as_mut() else {
                return Err(format!(
                    "unexpected key '{}' outside [[package]] section in Izel.lock",
                    key
                ));
            };
            match key {
                "name" | "version" | "source" | "checksum" => {
                    let slot = match key {
                        "name" => 0,
                        "version" => 1,
                        "source" => 2,
                        _ => 3,
                    };
                    if seen_pkg_keys[slot] {
                        return Err(format!(
                            "duplicate '{}' key in [[package]] section of Izel.lock",
                            key
                        ));
                    }
                    seen_pkg_keys[slot] = true;
                    let parsed = parse_quoted(val).ok_or_else(|| {
                        format!("invalid quoted value for '{}' in Izel.lock", key)
                    })?;
                    match key {
                        "name" => entry.name = parsed,
                        "version" => entry.version = parsed,
                        "source" => entry.source = Some(parsed),
                        _ => entry.checksum = Some(parsed),
                    }
                }
                _ => {
                    return Err(format!(
                        "unknown key '{}' in [[package]] section of Izel.lock",
                        key
                    ));
                }
            }
        } else {
            return Err(format!("malformed line in Izel.lock: '{}'", line));
        }
    }
    if let Some(entry) = current.take() {
        if entry.name.is_empty() || entry.version.is_empty() {
            return Err(
                "[[package]] entry in Izel.lock requires non-empty name and version".to_string(),
            );
        }
        if !seen_pkgs.insert((entry.name.clone(), entry.version.clone())) {
            return Err(format!(
                "duplicate [[package]] entry '{}@{}' in Izel.lock",
                entry.name, entry.version
            ));
        }
        packages.push(entry);
    }

    if !seen_version {
        return Err("missing top-level 'version' in Izel.lock".to_string());
    }

    Ok(Lockfile { version, packages })
}

fn escape_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() => out.push_str(&format!("\\u{:04x}", other as u32)),
            other => out.push(other),
        }
    }
    out
}

/// Render a [`Lockfile`] deterministically with packages sorted by `(name, version)`.
pub fn render_lockfile(lock: &Lockfile) -> String {
    let mut pkgs = lock.packages.clone();
    pkgs.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));

    let mut out = String::new();
    out.push_str("# This file is automatically @generated by izel.\n");
    out.push_str("# It is not intended for manual editing.\n");
    out.push_str(&format!("version = {}\n", lock.version));

    for pkg in pkgs {
        out.push_str("\n[[package]]\n");
        out.push_str(&format!("name = \"{}\"\n", escape_quoted(&pkg.name)));
        out.push_str(&format!("version = \"{}\"\n", escape_quoted(&pkg.version)));
        if let Some(source) = &pkg.source {
            out.push_str(&format!("source = \"{}\"\n", escape_quoted(source)));
        }
        if let Some(checksum) = &pkg.checksum {
            out.push_str(&format!("checksum = \"{}\"\n", escape_quoted(checksum)));
        }
    }
    out
}

fn extract_path_dep_or_err(dep_name: &str, raw_spec: &str) -> Result<String, String> {
    extract_path_from_dep(raw_spec).ok_or_else(|| {
        format!(
            "invalid path dependency specification for '{}': {}",
            dep_name, raw_spec
        )
    })
}

fn validate_lockfile_rel_path(rel_path: &str, pkg_name: &str) -> Result<(), String> {
    let p = Path::new(rel_path);
    if rel_path.is_empty()
        || rel_path.contains('\0')
        || p.is_absolute()
        || p.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err(format!(
            "invalid relative path '{}' for package '{}'",
            rel_path, pkg_name
        ));
    }
    Ok(())
}

fn read_dep_package_version(dep_dir: &Path) -> String {
    let manifest_path = dep_dir.join("Izel.toml");
    if let Ok(raw) = fs::read_to_string(&manifest_path) {
        if let Ok(m) = parse_manifest(&raw) {
            if !m.package.version.is_empty() {
                return m.package.version;
            }
        }
    }
    "0.0.0".to_string()
}

/// Generate a deterministic SHA-256 [`Lockfile`] from `Izel.toml` and local/cached packages.
pub fn generate_lockfile(
    project_root: &Path,
    cache_dir: Option<&Path>,
) -> Result<Lockfile, String> {
    let manifest_path = project_root.join("Izel.toml");
    let manifest_raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read {}: {}", manifest_path.display(), e))?;
    let manifest = crate::parse_manifest(&manifest_raw)?;
    generate_lockfile_from_manifest(project_root, &manifest, cache_dir)
}

pub fn generate_lockfile_from_manifest(
    project_root: &Path,
    manifest: &Manifest,
    cache_dir: Option<&Path>,
) -> Result<Lockfile, String> {
    let mut packages = Vec::new();

    if !manifest.package.name.is_empty() {
        let root_checksum = sha256_directory(project_root)?;
        packages.push(LockedPackage {
            name: manifest.package.name.clone(),
            version: manifest.package.version.clone(),
            source: Some("path+.".to_string()),
            checksum: Some(root_checksum),
        });
    }

    let mut dep_names: Vec<&String> = manifest.dependencies.keys().collect();
    dep_names.sort();

    for dep_name in dep_names {
        match &manifest.dependencies[dep_name] {
            Dependency::Version(ver) => {
                let source = format!("registry+{}", manifest.registry.index);
                let archive = resolve_cached_archive(cache_dir, dep_name, ver);
                let checksum = compute_registry_sha256(dep_name, ver, &source, archive.as_deref())?;
                packages.push(LockedPackage {
                    name: dep_name.clone(),
                    version: ver.clone(),
                    source: Some(source),
                    checksum: Some(checksum),
                });
            }
            Dependency::Path(raw_spec) => {
                let rel_path = extract_path_dep_or_err(dep_name, raw_spec)?;
                validate_lockfile_rel_path(&rel_path, dep_name)?;
                let dep_dir = project_root.join(&rel_path);
                let checksum = sha256_directory(&dep_dir)?;
                let version = read_dep_package_version(&dep_dir);
                packages.push(LockedPackage {
                    name: dep_name.clone(),
                    version,
                    source: Some(format!("path+{}", rel_path)),
                    checksum: Some(checksum),
                });
            }
            Dependency::Git(spec) => {
                let source = spec.canonical_source();
                let version = git_dep_version(spec);
                let git_dir = resolve_cached_git_dir(cache_dir, dep_name, &source, &version);
                let checksum =
                    compute_git_sha256_with_dir(dep_name, &version, &source, git_dir.as_deref())?;
                packages.push(LockedPackage {
                    name: dep_name.clone(),
                    version,
                    source: Some(source),
                    checksum: Some(checksum),
                });
            }
        }
    }

    packages.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(Lockfile {
        version: LOCKFILE_VERSION,
        packages,
    })
}

/// Verify `Izel.lock` against `Izel.toml` and on-disk / cached package contents.
///
/// - When `require_lockfile` is `true` (e.g. `--locked`, `--frozen`, `izel verify`),
///   a missing `Izel.lock` is an error.
/// - Supports both `sha256:<64-hex>` (v2) and legacy `fnv1a64:<16-hex>` (v1 IEP-008) digests.
fn read_optional_lockfile(
    lock_path: &Path,
    require_lockfile: bool,
) -> Result<Option<String>, String> {
    match fs::read_to_string(lock_path) {
        Ok(content) => Ok(Some(content)),
        Err(err)
            if err.kind() == std::io::ErrorKind::NotFound
                && fs::symlink_metadata(lock_path).is_err() =>
        {
            if require_lockfile {
                Err(format!(
                    "Izel.lock not found at {} (run `izel lock` to generate one)",
                    lock_path.display()
                ))
            } else {
                Ok(None)
            }
        }
        Err(err) => Err(format!("failed to read Izel.lock: {}", err)),
    }
}

pub fn verify_project_lockfile(
    project_root: &Path,
    cache_dir: Option<&Path>,
    require_lockfile: bool,
) -> Result<LockfileVerificationReport, String> {
    let lock_path = project_root.join("Izel.lock");
    let Some(lock_content) = read_optional_lockfile(&lock_path, require_lockfile)? else {
        return Ok(LockfileVerificationReport {
            verified_packages: 0,
            lockfile_version: 0,
        });
    };
    verify_project_lockfile_with_content(project_root, &lock_content, cache_dir, require_lockfile)
}

pub fn verify_project_lockfile_with_manifest(
    project_root: &Path,
    manifest: &Manifest,
    lock_path: &Path,
    cache_dir: Option<&Path>,
    require_lockfile: bool,
) -> Result<LockfileVerificationReport, String> {
    let Some(lock_content) = read_optional_lockfile(lock_path, require_lockfile)? else {
        return Ok(LockfileVerificationReport {
            verified_packages: 0,
            lockfile_version: 0,
        });
    };
    verify_project_lockfile_content(
        project_root,
        manifest,
        &lock_content,
        cache_dir,
        require_lockfile,
    )
}

pub fn verify_project_lockfile_with_content(
    project_root: &Path,
    lock_content: &str,
    cache_dir: Option<&Path>,
    require_lockfile: bool,
) -> Result<LockfileVerificationReport, String> {
    let manifest_path = project_root.join("Izel.toml");
    let manifest_raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read Izel.toml: {}", e))?;
    let manifest = crate::parse_manifest(&manifest_raw)?;
    verify_project_lockfile_content(
        project_root,
        &manifest,
        lock_content,
        cache_dir,
        require_lockfile,
    )
}

fn verify_project_lockfile_content(
    project_root: &Path,
    manifest: &Manifest,
    lock_content: &str,
    cache_dir: Option<&Path>,
    require_lockfile: bool,
) -> Result<LockfileVerificationReport, String> {
    let lock = parse_lockfile(lock_content)?;
    if require_lockfile && lock.version < 2 {
        return Err(format!(
            "Izel.lock version {} is below required v2 (run `izel lock` to upgrade with SHA-256 checksums)",
            lock.version
        ));
    }

    let mut locked_by_name: BTreeMap<&str, &LockedPackage> = BTreeMap::new();
    for pkg in &lock.packages {
        if locked_by_name.insert(pkg.name.as_str(), pkg).is_some() {
            return Err(format!(
                "Izel.lock contains duplicate entry for package '{}'",
                pkg.name
            ));
        }
    }

    // 1. Verify root package entry matches Izel.toml
    if !manifest.package.name.is_empty() {
        match locked_by_name.get(manifest.package.name.as_str()) {
            None => {
                return Err(format!(
                    "Izel.lock missing root package entry '{}'",
                    manifest.package.name
                ));
            }
            Some(pkg) if pkg.version != manifest.package.version => {
                return Err(format!(
                    "Izel.lock package version mismatch for '{}': locked {} != manifest {}",
                    manifest.package.name, pkg.version, manifest.package.version
                ));
            }
            Some(pkg) if lock.version >= 2 && pkg.source.as_deref() != Some("path+.") => {
                return Err(format!(
                    "Izel.lock v{} root package '{}' must have source 'path+.' (found {:?})",
                    lock.version, manifest.package.name, pkg.source
                ));
            }
            Some(_) => {}
        }
    }

    // 2. Verify every declared dependency exists in Izel.lock with matching version/source
    for (dep_name, dep) in &manifest.dependencies {
        let pkg = locked_by_name.get(dep_name.as_str()).ok_or_else(|| {
            format!(
                "Izel.lock missing dependency '{}' declared in Izel.toml",
                dep_name
            )
        })?;
        match dep {
            Dependency::Version(ver) => {
                if &pkg.version != ver {
                    return Err(format!(
                        "Izel.lock dependency version mismatch for '{}': locked {} != manifest {}",
                        dep_name, pkg.version, ver
                    ));
                }
                if lock.version >= 2 {
                    let expected_src = format!("registry+{}", manifest.registry.index);
                    if pkg.source.as_deref() != Some(expected_src.as_str()) {
                        return Err(format!(
                            "Izel.lock v{} registry source mismatch for '{}': locked {:?} != expected '{}'",
                            lock.version, dep_name, pkg.source, expected_src
                        ));
                    }
                }
            }
            Dependency::Path(raw_spec) => {
                let rel_path = extract_path_dep_or_err(dep_name, raw_spec)?;
                validate_lockfile_rel_path(&rel_path, dep_name)?;
                let expected_src = format!("path+{}", rel_path);
                if pkg.source.as_deref() != Some(expected_src.as_str()) {
                    return Err(format!(
                        "Izel.lock path source mismatch for '{}': locked {:?} != expected '{}'",
                        dep_name, pkg.source, expected_src
                    ));
                }
            }
            Dependency::Git(spec) => {
                let expected_src = spec.canonical_source();
                if pkg.source.as_deref() != Some(expected_src.as_str()) {
                    return Err(format!(
                        "Izel.lock git source mismatch for '{}': locked {:?} != expected '{}'",
                        dep_name, pkg.source, expected_src
                    ));
                }
                let expected_ver = spec.ref_label();
                if pkg.version != expected_ver {
                    return Err(format!(
                        "Izel.lock git version mismatch for '{}': locked '{}' != expected '{}'",
                        dep_name, pkg.version, expected_ver
                    ));
                }
            }
        }
    }

    // 2b. Reject extraneous [[package]] entries not declared in Izel.toml (package manifests)
    if !manifest.package.name.is_empty() {
        for pkg in &lock.packages {
            if pkg.name != manifest.package.name && !manifest.dependencies.contains_key(&pkg.name) {
                return Err(format!(
                    "Izel.lock contains extraneous package '{}' not declared in Izel.toml",
                    pkg.name
                ));
            }
        }
    }

    // 3. Verify every package checksum in Izel.lock
    for pkg in &lock.packages {
        let Some(checksum) = &pkg.checksum else {
            if lock.version >= 2 {
                return Err(format!(
                    "Izel.lock v{} entry '{}@{}' is missing a SHA-256 checksum",
                    lock.version, pkg.name, pkg.version
                ));
            }
            continue;
        };

        let Some(source) = &pkg.source else {
            if lock.version >= 2 {
                return Err(format!(
                    "Izel.lock v{} entry '{}@{}' is missing a source",
                    lock.version, pkg.name, pkg.version
                ));
            }
            continue;
        };

        if let Some(hex_part) = checksum.strip_prefix("sha256:") {
            if hex_part.len() != 64
                || !hex_part
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Err(format!(
                    "Izel.lock malformed SHA-256 checksum for '{}@{}': {}",
                    pkg.name, pkg.version, checksum
                ));
            }
            let expected = if let Some(rel_path) = source.strip_prefix("path+") {
                validate_lockfile_rel_path(rel_path, &pkg.name)?;
                let target_dir = if rel_path == "." {
                    project_root.to_path_buf()
                } else {
                    project_root.join(rel_path)
                };
                sha256_directory(&target_dir)?
            } else if source.starts_with("git+") {
                let git_dir = resolve_cached_git_dir(cache_dir, &pkg.name, source, &pkg.version);
                compute_git_sha256_with_dir(&pkg.name, &pkg.version, source, git_dir.as_deref())?
            } else {
                let archive = resolve_cached_archive(cache_dir, &pkg.name, &pkg.version);
                compute_registry_sha256(&pkg.name, &pkg.version, source, archive.as_deref())?
            };
            if checksum != &expected {
                return Err(format!(
                    "Izel.lock SHA-256 checksum mismatch for '{}@{}': locked {} != expected {}",
                    pkg.name, pkg.version, checksum, expected
                ));
            }
        } else if checksum.starts_with("fnv1a64:") {
            if lock.version >= 2 {
                return Err(format!(
                    "Izel.lock v{} forbids legacy fnv1a64 checksum for '{}@{}'; regenerate with `izel lock`",
                    lock.version, pkg.name, pkg.version
                ));
            }
            let expected =
                crate::resolve::compute_legacy_fnv1a64_checksum(&pkg.name, &pkg.version, source);
            if checksum != &expected {
                return Err(format!(
                    "Izel.lock checksum mismatch for '{}@{}': locked {} != expected {}",
                    pkg.name, pkg.version, checksum, expected
                ));
            }
        } else {
            return Err(format!(
                "Izel.lock unsupported checksum algorithm for '{}@{}': {}",
                pkg.name, pkg.version, checksum
            ));
        }
    }

    Ok(LockfileVerificationReport {
        verified_packages: lock.packages.len(),
        lockfile_version: lock.version,
    })
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::{
        generate_lockfile, parse_lockfile, render_lockfile, verify_project_lockfile,
        LOCKFILE_VERSION,
    };
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("izel-lockfile-{}-{}", label, nonce))
    }

    #[test]
    fn generate_render_parse_and_verify_sha256_lockfile() {
        let root = temp_dir("roundtrip");
        let dep = root.join("local_math");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(dep.join("src")).unwrap();

        fs::write(
            dep.join("Izel.toml"),
            "[package]\nname = \"local_math\"\nversion = \"0.2.0\"\n",
        )
        .unwrap();
        fs::write(
            dep.join("src/lib.iz"),
            "open forge add(a: i32, b: i32) -> i32 { a + b }\n",
        )
        .unwrap();

        fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlocal_math = { path = \"local_math\" }\nstd_ext = \"1.2.3\"\n",
        )
        .unwrap();
        fs::write(
            root.join("src/main.iz"),
            "forge main() -> i32 { give 0; }\n",
        )
        .unwrap();

        let lock = generate_lockfile(&root, None).expect("generate lockfile");
        assert_eq!(lock.version, LOCKFILE_VERSION);
        assert_eq!(lock.packages.len(), 3);
        for pkg in &lock.packages {
            let sum = pkg.checksum.as_deref().expect("checksum present");
            assert!(sum.starts_with("sha256:"), "expected sha256: {}", sum);
            assert_eq!(sum.len(), 71);
        }

        let rendered = render_lockfile(&lock);
        let reparsed = parse_lockfile(&rendered).expect("reparse");
        assert_eq!(reparsed, lock);

        fs::write(root.join("Izel.lock"), &rendered).unwrap();
        let report = verify_project_lockfile(&root, None, true).expect("verify should pass");
        assert_eq!(report.verified_packages, 3);
        assert_eq!(report.lockfile_version, 2);

        // Tampering with local path dependency source must fail verification
        fs::write(
            dep.join("src/lib.iz"),
            "open forge add(a: i32, b: i32) -> i32 { a - b }\n",
        )
        .unwrap();
        let err = verify_project_lockfile(&root, None, true).unwrap_err();
        assert!(
            err.contains("SHA-256 checksum mismatch"),
            "unexpected error: {}",
            err
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn verify_rejects_missing_lockfile_when_required() {
        let root = temp_dir("missing");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        // Optional check passes
        let opt = verify_project_lockfile(&root, None, false).unwrap();
        assert_eq!(opt.verified_packages, 0);

        // Required check (--locked / izel verify) fails
        let err = verify_project_lockfile(&root, None, true).unwrap_err();
        assert!(err.contains("Izel.lock not found"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn v2_lockfile_rejects_missing_source_and_fnv1a64_downgrade_and_absolute_path() {
        let dir = std::env::temp_dir().join(format!(
            "izel_lock_sec_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"secapp\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = \"1.0.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("src/main.iz"), "forge main() -> int { give 0 }\n").unwrap();

        let missing_source = concat!(
            "version = 2\n\n",
            "[[package]]\n",
            "name = \"secapp\"\n",
            "version = \"0.1.0\"\n",
            "checksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n"
        );
        fs::write(dir.join("Izel.lock"), missing_source).unwrap();
        let err = verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(err.contains("source"), "unexpected error: {}", err);

        let legacy_chk =
            crate::resolve::compute_legacy_fnv1a64_checksum("secapp", "0.1.0", "path+.");
        let foo_chk = crate::resolve::compute_legacy_fnv1a64_checksum(
            "foo",
            "1.0.0",
            "registry+https://registry.izel.dev/index",
        );
        let downgrade = format!(
            "version = 2\n\n[[package]]\nname = \"secapp\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"{}\"\n\n[[package]]\nname = \"foo\"\nversion = \"1.0.0\"\nsource = \"registry+https://registry.izel.dev/index\"\nchecksum = \"{}\"\n",
            legacy_chk, foo_chk
        );
        fs::write(dir.join("Izel.lock"), downgrade).unwrap();
        let err = verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(
            err.contains("forbids legacy fnv1a64"),
            "unexpected error: {}",
            err
        );

        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"secapp\"\nversion = \"0.1.0\"\n\n[dependencies]\nevil = { path = \"/etc\" }\n",
        )
        .unwrap();
        let err = generate_lockfile(&dir, None).unwrap_err();
        assert!(
            err.contains("invalid relative path"),
            "unexpected error: {}",
            err
        );

        assert_eq!(
            crate::manifest::extract_path_from_dep(r#"{ subpath = "evil", path = "../real" }"#),
            None
        );
        assert_eq!(
            crate::manifest::extract_path_from_dep(r#"{ path = "../real" }"#),
            Some("../real".to_string())
        );
        assert_eq!(
            crate::manifest::extract_path_from_dep("{ path = '../single' }"),
            Some("../single".to_string())
        );
        assert_eq!(
            crate::manifest::extract_path_from_dep(r#"{ path_foo = "bar" }"#),
            None
        );
        assert_eq!(
            crate::manifest::extract_path_from_dep(r#""1.0.0-path""#),
            None
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0291_lockfile_registry_cache_parse_and_verify_paths() {
        let dir = temp_dir("v0291_full");
        let cache = dir.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let archive = cache.join("demo-1.0.0.izpkg");
        fs::write(&archive, b"archive-bytes").unwrap();

        // Cached archive lookup & registry sha256 with and without cache
        assert_eq!(
            super::resolve_cached_archive(Some(&cache), "demo", "1.0.0"),
            Some(archive.clone())
        );
        assert_eq!(
            super::resolve_cached_archive(Some(&cache), "../bad", "1.0.0"),
            None
        );
        let h_cached =
            super::compute_registry_sha256("demo", "1.0.0", "https://reg.example", Some(&cache))
                .unwrap();
        assert!(h_cached.starts_with("sha256:"));
        let h_uncached =
            super::compute_registry_sha256("demo", "1.0.0", "https://reg.example", None).unwrap();
        assert!(h_uncached.starts_with("sha256:"));
        assert_eq!(h_cached.len(), 71);

        // Path validation error branches
        assert!(super::validate_lockfile_rel_path("", "p").is_err());
        assert!(super::validate_lockfile_rel_path("../escape", "p").is_err());
        assert!(super::validate_lockfile_rel_path("a\0b", "p").is_err());

        // Parse lockfile error branches (unsupported version, missing name/version/checksum)
        assert!(super::parse_lockfile("version = abc\n").is_err());
        assert!(super::parse_lockfile("version = 99\n").is_err());
        assert!(super::parse_lockfile("version = 2\n[[package]]\nname = \"a\"\n").is_err());
        assert!(super::parse_lockfile(
            "version = 2\n[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n"
        )
        .is_ok());

        // read_dep_package_version fallback when Izel.toml is missing
        assert_eq!(super::read_dep_package_version(&cache), "0.0.0");

        // Project with a registry dep + path dep verified against rendered lockfile and tampered lockfile
        let proj = dir.join("proj");
        let dep_dir = proj.join("local_dep");
        fs::create_dir_all(&proj).unwrap();
        fs::create_dir_all(&dep_dir).unwrap();
        fs::write(dep_dir.join("main.iz"), "forge helper() -> int { give 1 }").unwrap();
        fs::write(
            proj.join("Izel.toml"),
            format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nlocal_dep = {{ path = \"{}\" }}\ndemo = \"1.0.0\"\n",
                "local_dep"
            ),
        )
        .unwrap();
        let lock = super::generate_lockfile(&proj, Some(&cache)).unwrap();
        let rendered = super::render_lockfile(&lock);
        fs::write(proj.join("Izel.lock"), &rendered).unwrap();
        let rep = super::verify_project_lockfile(&proj, Some(&cache), true).unwrap();
        assert!(rep.verified_packages >= 1);

        // Tamper with dep file to trigger checksum mismatch
        fs::write(dep_dir.join("main.iz"), "forge helper() -> int { give 2 }").unwrap();
        assert!(super::verify_project_lockfile(&proj, Some(&cache), true).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0292_lockfile_error_paths_and_edge_cases() {
        let dir = std::env::temp_dir().join(format!(
            "izel_lock_v0292_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. Missing Izel.toml for generate & verify
        assert!(super::generate_lockfile(&dir, None).is_err());
        assert!(super::verify_project_lockfile(&dir, None, true).is_err());

        // 2. parse_lockfile rejects unknown section, unknown key, and empty name/version
        assert!(super::parse_lockfile(
            "version = 2\n\n[[package]]\nname = \"a\"\nversion = \"1.0.0\"\nunknown_key = \"x\"\n",
        )
        .is_err());
        assert!(super::parse_lockfile(
            "version = 2\n\n[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n\n[other_section]\n",
        )
        .is_err());
        assert!(super::parse_lockfile(
            "version = 2\n\n[[package]]\nname = \"a\"\n\n[[package]]\nname = \"b\"\nversion = \"1.0.0\"\n",
        )
        .is_err());
        assert!(
            super::parse_lockfile("version = 2\n\n[[package]]\nversion = \"1.0.0\"\n",).is_err()
        );

        // 3. Invalid path dependency spec in generate_lockfile
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nbad = { path = }\n",
        )
        .unwrap();
        let _ = super::generate_lockfile(&dir, None);

        // 4. Valid project with registry + path dep
        let dep_dir = dir.join("dep_a");
        fs::create_dir_all(&dep_dir).unwrap();
        fs::write(
            dep_dir.join("Izel.toml"),
            "[package]\nname = \"dep_a\"\nversion = \"0.2.0\"\n",
        )
        .unwrap();
        fs::write(dep_dir.join("main.iz"), "forge ok() -> int { give 1 }\n").unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ndep_a = { path = \"dep_a\" }\nreg_b = \"1.2.3\"\n",
        )
        .unwrap();
        let cache = dir.join("cache");
        fs::create_dir_all(&cache).unwrap();

        // Missing cached archive -> checksum_cached_registry_package error via unreadable dir path
        let bad_archive = cache.join("reg_b-1.2.3.tar.gz");
        fs::create_dir_all(&bad_archive).unwrap(); // directory instead of file triggers fs::read error!
        let _ = super::generate_lockfile(&dir, Some(&cache));
        let _ = fs::remove_dir_all(&bad_archive);

        // Now valid lockfile generation
        let lock = super::generate_lockfile(&dir, Some(&cache)).unwrap();
        assert!(lock.packages.len() >= 3);

        // 5. verify_project_lockfile error branches:
        // (a) v1 lockfile with require_lockfile=true
        fs::write(dir.join("Izel.lock"), "version = 1\n").unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (b) duplicate package entry
        fs::write(
            dir.join("Izel.lock"),
            "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (c) missing root package entry
        fs::write(
            dir.join("Izel.lock"),
            "version = 2\n\n[[package]]\nname = \"other\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (d) missing dependency in lockfile
        fs::write(
            dir.join("Izel.lock"),
            "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n",
        )
        .unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (e) registry version mismatch
        fs::write(
            dir.join("Izel.lock"),
            "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"dep_a\"\nversion = \"0.2.0\"\nsource = \"path+dep_a\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"reg_b\"\nversion = \"9.9.9\"\nsource = \"registry+wrong\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n",
        )
        .unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (f) registry source mismatch
        fs::write(
            dir.join("Izel.lock"),
            "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"dep_a\"\nversion = \"0.2.0\"\nsource = \"path+dep_a\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"reg_b\"\nversion = \"1.2.3\"\nsource = \"registry+wrong\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n",
        )
        .unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (g) path source mismatch
        fs::write(
            dir.join("Izel.lock"),
            "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"dep_a\"\nversion = \"0.2.0\"\nsource = \"path+wrong\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"reg_b\"\nversion = \"1.2.3\"\nsource = \"registry+https://registry.izel-lang.org\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n",
        )
        .unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (h) missing checksum in v2
        let base_ok = super::render_lockfile(&lock);
        let no_ck = base_ok
            .lines()
            .filter(|l| !l.starts_with("checksum ="))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(dir.join("Izel.lock"), &no_ck).unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (i) malformed sha256 checksum
        let bad_hex = base_ok.replacen("sha256:", "sha256:ZZZZ", 1);
        fs::write(dir.join("Izel.lock"), &bad_hex).unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (j) unsupported checksum algorithm
        let bad_alg = base_ok.replacen("sha256:", "md5:", 1);
        fs::write(dir.join("Izel.lock"), &bad_alg).unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        // (k) missing source in v2 (extra package with checksum but no source)
        let extra_no_src = format!("{}\n[[package]]\nname = \"orphan\"\nversion = \"0.1.0\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n", base_ok);
        fs::write(dir.join("Izel.lock"), &extra_no_src).unwrap();
        assert!(super::verify_project_lockfile(&dir, Some(&cache), true).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0292_lockfile_missing_manifest_bad_path_and_source_mismatch() {
        let dir = std::env::temp_dir().join(format!("izel_lock_v0292_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // L314: verify_project_lockfile with missing Izel.toml
        let err = verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(err.contains("Izel.toml") || err.contains("Izel.lock"));
        std::fs::write(dir.join("Izel.lock"), "version = 2\n").unwrap();
        let err2 = verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(err2.contains("Izel.toml"));

        // L53-58: compute_registry_sha256 on unreadable archive file
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let unrd = dir.join("unreadable.izpkg");
            std::fs::write(&unrd, b"secret").unwrap();
            std::fs::set_permissions(&unrd, std::fs::Permissions::from_mode(0o000)).unwrap();
            let _ = super::compute_registry_sha256("a", "1.0.0", "https://r", Some(&unrd));
            let _ = std::fs::set_permissions(&unrd, std::fs::Permissions::from_mode(0o644));
        }

        // L262-266: generate_lockfile with malformed path dep spec
        std::fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nbad = \"{ path = }\"\n",
        )
        .unwrap();
        let _ = generate_lockfile(&dir, None);

        // L397-400: path source mismatch in Izel.lock
        let dep_dir = dir.join("dep_a");
        std::fs::create_dir_all(&dep_dir).unwrap();
        std::fs::write(
            dep_dir.join("Izel.toml"),
            "[package]\nname = \"dep_a\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ndep_a = { path = \"dep_a\" }\n",
        )
        .unwrap();
        let mut lf = generate_lockfile(&dir, None).unwrap();
        if let Some(pkg) = lf.packages.iter_mut().find(|p| p.name == "dep_a") {
            pkg.source = Some("path+other_dir".to_string());
        }
        std::fs::write(dir.join("Izel.lock"), render_lockfile(&lf)).unwrap();
        let mismatch = verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(!mismatch.is_empty());

        // L389-393: verify_project_lockfile with malformed path dep spec in manifest
        std::fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ndep_a = \"{ path = }\"\n",
        )
        .unwrap();
        let _ = verify_project_lockfile(&dir, None, true);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0292_lockfile_v1_missing_source_skips_verification() {
        let dir = std::env::temp_dir().join(format!("izel_lock_v1_nosrc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let valid_sha = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
        std::fs::write(
            dir.join("Izel.lock"),
            format!(
                "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nchecksum = \"{}\"\n",
                valid_sha
            ),
        )
        .unwrap();
        // v1 lockfile entry with checksum present and source absent hits L425 continue
        verify_project_lockfile(&dir, None, false).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lockfile_roundtrip_and_verification_supports_git_dependencies() {
        let dir = temp_dir("git_dep_lock");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("src/main.iz"),
            "forge main() -> int { return 0; }\n",
        )
        .unwrap();
        fs::write(
            dir.join("Izel.toml"),
            r#"[package]
name = "git_app"
version = "0.1.0"

[dependencies]
izel_http = { git = "https://github.com/VoxDroid/izel-http.git", tag = "v0.1.0" }
"#,
        )
        .unwrap();

        let lock = generate_lockfile(&dir, None).expect("lockfile with git dep should generate");
        let rendered = render_lockfile(&lock);
        fs::write(dir.join("Izel.lock"), &rendered).unwrap();

        let parsed = parse_lockfile(&rendered).expect("rendered lockfile should parse");
        assert_eq!(parsed.version, LOCKFILE_VERSION);
        assert!(parsed.packages.iter().any(|p| p.name == "izel_http"
            && p.source.as_deref()
                == Some("git+https://github.com/VoxDroid/izel-http.git#tag=v0.1.0")));

        let report =
            verify_project_lockfile(&dir, None, true).expect("git lockfile should verify cleanly");
        assert_eq!(report.verified_packages, 2);

        // Mutate git tag in manifest to trigger git source mismatch error
        fs::write(
            dir.join("Izel.toml"),
            r#"[package]
name = "git_app"
version = "0.1.0"

[dependencies]
izel_http = { git = "https://github.com/VoxDroid/izel-http.git", tag = "v0.2.0" }
"#,
        )
        .unwrap();
        let err = verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(
            err.contains("git source mismatch"),
            "unexpected err: {}",
            err
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0301_lockfile_invalid_path_spec_and_empty_version() {
        let dir = std::env::temp_dir().join(format!(
            "izel_lock_v0301_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dep_dir = dir.join("sub");
        std::fs::create_dir_all(&dep_dir).unwrap();
        // Empty version in sub manifest -> falls back to "0.0.0"
        std::fs::write(dep_dir.join("Izel.toml"), "[package]\nname = \"sub\"\n").unwrap();
        assert_eq!(super::read_dep_package_version(&dep_dir), "0.0.0");

        // Invalid path spec in generate_lockfile_from_manifest
        let mut manifest =
            crate::manifest::parse_manifest("[package]\nname = \"root\"\nversion = \"0.1.0\"\n")
                .unwrap();
        manifest.dependencies.insert(
            "bad".to_string(),
            crate::manifest::Dependency::Path("{ not_path = \"x\" }".to_string()),
        );
        let err = super::generate_lockfile_from_manifest(&dir, &manifest, None).unwrap_err();
        assert!(err.contains("invalid path dependency specification"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_lockfile_reports_unreadable_lock() {
        let dir = std::env::temp_dir().join(format!(
            "izel_lockfile_err_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("Izel.lock")).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let err = verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(err.contains("failed to read Izel.lock"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lockfile_edge_branches_validation_and_parsing() {
        let dir = std::env::temp_dir().join(format!(
            "izel_lockfile_edge_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();

        // resolve_cached_archive bad segments: empty, '/', '\'
        for bad in ["", "a/b", r"a\b"] {
            assert!(super::resolve_cached_archive(Some(&dir), bad, "1.0.0").is_none());
            assert!(super::resolve_cached_archive(Some(&dir), "ok", bad).is_none());
        }

        // Unquoted value and singular [package] header are rejected in strict lockfile parsing
        assert!(super::parse_lockfile("version = 1\n[[package]]\nname = unquoted\n").is_err());
        assert!(super::parse_lockfile(
            "version = 1\n[package]\nname = \"alpha\"\nversion = \"0.1.0\"\n"
        )
        .is_err());
        assert!(super::parse_lockfile("version = 1\nnot_a_kv_line\n").is_err());
        let raw = "version = 1\n[[package]]\nname = \"alpha\"\nversion = \"0.1.0\"\n[[package]]\nname = \"beta\"\nversion = \"0.2.0\"\n";
        let parsed = super::parse_lockfile(raw).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.packages.len(), 2);
        let serialized = super::render_lockfile(&parsed);
        assert!(serialized.contains("name = \"alpha\""));
        assert!(!serialized.contains("source = "));

        // Empty manifest package name in generate_lockfile_from_manifest
        let manifest =
            crate::manifest::parse_manifest("[package]\nname = \"\"\nversion = \"0.1.0\"\n")
                .unwrap();
        let gen = super::generate_lockfile_from_manifest(&dir, &manifest, None).unwrap();
        assert!(gen.packages.is_empty());

        // Non-hex checksum in v2 lockfile
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"root\"\nversion = \"1.0.0\"\n\n[dependencies]\npkg = \"1.0.0\"\n",
        )
        .unwrap();
        let mut bad_hex = super::generate_lockfile(&dir, None).unwrap();
        for pkg in &mut bad_hex.packages {
            if pkg.name == "pkg" {
                pkg.checksum = Some(format!("sha256:{}", "z".repeat(64)));
            }
        }
        fs::write(dir.join("Izel.lock"), super::render_lockfile(&bad_hex)).unwrap();
        let err = super::verify_project_lockfile(&dir, None, true).unwrap_err();
        assert!(err.contains("malformed SHA-256 checksum"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lockfile_v1_valid_fnv1a64_and_header_and_bad_dep_manifest() {
        // Unknown section header is rejected
        assert!(super::parse_lockfile("version = 2\n[meta]\n").is_err());

        let dir = std::env::temp_dir().join(format!("izel_lock_v1_valid_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("baddep")).unwrap();
        // Unparseable Izel.toml in path dep falls back to 0.0.0
        fs::write(dir.join("baddep/Izel.toml"), "[[unclosed\n").unwrap();
        assert_eq!(
            super::read_dep_package_version(&dir.join("baddep")),
            "0.0.0"
        );

        // v1 lockfile with Dependency::Version and matching fnv1a64 checksum
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nmath = \"1.0.0\"\n",
        )
        .unwrap();
        let src = "registry+https://registry.izel-lang.org/index";
        let app_sum = crate::resolve::compute_legacy_fnv1a64_checksum("app", "0.1.0", "path+.");
        let math_sum = crate::resolve::compute_legacy_fnv1a64_checksum("math", "1.0.0", src);
        let lock_txt = format!(
            "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"{app_sum}\"\n\n[[package]]\nname = \"math\"\nversion = \"1.0.0\"\nsource = \"{src}\"\nchecksum = \"{math_sum}\"\n"
        );
        fs::write(dir.join("Izel.lock"), lock_txt).unwrap();
        let report = super::verify_project_lockfile(&dir, None, false).unwrap();
        assert_eq!(report.lockfile_version, 1);
        assert_eq!(report.verified_packages, 2);

        // Wave 5D-1: cover version mismatch (L376-379), empty package name (L368), checksum mismatch (L503-507), lock v2 (L444)
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.2.0\"\n",
        )
        .unwrap();
        assert!(super::verify_project_lockfile(&dir, None, false).is_err());

        fs::write(dir.join("Izel.toml"), "[workspace]\nmembers = []\n").unwrap();
        let _ = super::verify_project_lockfile(&dir, None, false);

        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let bad_lock = "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"0000\"\n";
        fs::write(dir.join("Izel.lock"), bad_lock).unwrap();
        assert!(super::verify_project_lockfile(&dir, None, false).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave7_lockfile_error_paths() {
        // L107: unclosed quoted value
        assert!(super::parse_quoted("\"unterminated").is_none());

        let base = std::env::temp_dir().join(format!(
            "izel_lock_w7_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&base);

        // L248 / L346: invalid manifest syntax
        std::fs::write(base.join("Izel.toml"), "[invalid\n").unwrap();
        assert!(generate_lockfile(&base, None).is_err());
        std::fs::write(base.join("Izel.lock"), "version = 1\n").unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L349: valid manifest + invalid lockfile
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(base.join("Izel.lock"), "version = 999\n").unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L289: missing path dependency directory
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nmissing = { path = \"deps/nope\" }\n",
        )
        .unwrap();
        assert!(generate_lockfile(&base, None).is_err());

        // L419 / L420: bad path dep spec & parent escape in verify
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nbad = { path = \"../escape\" }\n",
        )
        .unwrap();
        let valid_lock = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:00\"\n";
        std::fs::write(base.join("Izel.lock"), valid_lock).unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L475: lockfile entry with invalid rel_path
        let bad_lock = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+../escape\"\nchecksum = \"sha256:00\"\n";
        std::fs::write(base.join("Izel.lock"), bad_lock).unwrap();
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L481: lockfile entry with nonexistent path dir
        let miss_dir_lock = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+no_such_dir\"\nchecksum = \"sha256:00\"\n";
        std::fs::write(base.join("Izel.lock"), miss_dir_lock).unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L444 F (v1 lockfile with valid fnv1a64) & L503 T (v1 lockfile with mismatched fnv1a64)
        let mismatch_fnv = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"fnv1a64:0000000000000000\"\n";
        std::fs::write(base.join("Izel.lock"), mismatch_fnv).unwrap();
        assert!(verify_project_lockfile(&base, None, false).is_err());

        let no_cksum_v1 = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\n";
        std::fs::write(base.join("Izel.lock"), no_cksum_v1).unwrap();
        assert!(verify_project_lockfile(&base, None, false).is_ok());

        // Wave 11: close all 8 remaining `?` regions in lockfile.rs
        // L260: generate_lockfile on nonexistent project_root
        let m_root =
            crate::manifest::parse_manifest("[package]\nname = \"app\"\nversion = \"0.1.0\"\n")
                .unwrap();
        assert!(super::generate_lockfile_from_manifest(
            &base.join("does_not_exist"),
            &m_root,
            None
        )
        .is_err());

        // L277 & L486: compute_registry_sha256 error when cached archive is unreadable
        let bad_cache = base.join("bad_cache");
        std::fs::create_dir_all(&bad_cache).unwrap();
        let reg_archive = bad_cache.join("regpkg-1.0.0.izpkg");
        std::fs::write(&reg_archive, b"archive").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&reg_archive, std::fs::Permissions::from_mode(0o000));
        }
        let m_reg = crate::manifest::parse_manifest(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nregpkg = \"1.0.0\"\n",
        )
        .unwrap();
        assert!(super::generate_lockfile_from_manifest(&base, &m_reg, Some(&bad_cache)).is_err());
        let reg_lock = "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"regpkg\"\nversion = \"1.0.0\"\nsource = \"registry+https://registry.izel-lang.org/index\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nregpkg = \"1.0.0\"\n",
        )
        .unwrap();
        std::fs::write(base.join("Izel.lock"), reg_lock).unwrap();
        assert!(verify_project_lockfile(&base, Some(&bad_cache), true).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&reg_archive, std::fs::Permissions::from_mode(0o644));
        }

        // L349: parse_lockfile error in verify_project_lockfile
        std::fs::write(base.join("Izel.lock"), "version = not_a_number\n").unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L419: extract_path_dep_or_err error in verify_project_lockfile
        std::fs::write(base.join("Izel.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nlocal = { path = \"\" }\n").unwrap();
        let lock_local = "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"local\"\nversion = \"0.0.0-path\"\nsource = \"path+sub\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        std::fs::write(base.join("Izel.lock"), lock_local).unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L420: validate_lockfile_rel_path error on manifest path dep
        std::fs::write(base.join("Izel.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nlocal = { path = \"../escape\" }\n").unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L475: validate_lockfile_rel_path error on lockfile source
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let lock_escape = "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+../escape\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        std::fs::write(base.join("Izel.lock"), lock_escape).unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L481: sha256_directory error on v2 lockfile with nonexistent path dir
        let lock_miss = "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+no_such_dir\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        std::fs::write(base.join("Izel.lock"), lock_miss).unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_w11d_lockfile_remaining_five_err_edges() {
        let base = std::env::temp_dir().join(format!(
            "izel_lock_w11d_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("src")).unwrap();
        std::fs::write(base.join("src/main.iz"), "forge main() {}\n").unwrap();
        let cache = base.with_extension("cache");
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        let unrd_pkg = cache.join("regdep-1.0.0.izpkg");
        std::fs::write(&unrd_pkg, b"pkg").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&unrd_pkg, std::fs::Permissions::from_mode(0o000)).unwrap();
        }

        // L277: generate_lockfile_from_manifest compute_registry_sha256? Err
        std::fs::write(
            base.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nregdep = \"1.0.0\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        assert!(generate_lockfile(&base, Some(&cache)).is_err());

        // Generate valid lockfile without cache, then verify WITH unreadable cache -> hits L486!
        let valid_lock = generate_lockfile(&base, None).unwrap();
        let valid_text = render_lockfile(&valid_lock);
        std::fs::write(base.join("Izel.lock"), &valid_text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(verify_project_lockfile(&base, Some(&cache), true).is_err());
            let _ = std::fs::set_permissions(&unrd_pkg, std::fs::Permissions::from_mode(0o644));
        }

        // L475: extra package in Izel.lock with source = "path+../escape"
        let lock_escape = format!(
            "{}\n[[package]]\nname = \"extra_esc\"\nversion = \"0.1.0\"\nsource = \"path+../escape\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n",
            valid_text
        );
        std::fs::write(base.join("Izel.lock"), &lock_escape).unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L481: extra package in Izel.lock with source = "path+no_such_dir"
        let lock_miss = format!(
            "{}\n[[package]]\nname = \"extra_miss\"\nversion = \"0.1.0\"\nsource = \"path+no_such_dir\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n",
            valid_text
        );
        std::fs::write(base.join("Izel.lock"), &lock_miss).unwrap();
        assert!(verify_project_lockfile(&base, None, true).is_err());

        // L419: verify_project_lockfile_with_manifest extract_path_dep_or_err? Err on Dependency::Path with bad spec
        let mut bad_manifest =
            crate::parse_manifest("[package]\nname = \"app\"\nversion = \"0.1.0\"\n").unwrap();
        bad_manifest.dependencies.insert(
            "badp".to_string(),
            crate::Dependency::Path("{ path = }".to_string()),
        );
        let root_hash_badp = crate::sha256::sha256_directory(&base).unwrap();
        let lock_badp = format!(
            "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"{}\"\n\n[[package]]\nname = \"badp\"\nversion = \"0.1.0\"\nsource = \"path+sub\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n",
            root_hash_badp
        );
        std::fs::write(base.join("Izel.lock"), &lock_badp).unwrap();
        let err_badp = super::verify_project_lockfile_with_manifest(
            &base,
            &bad_manifest,
            &base.join("Izel.lock"),
            None,
            true,
        )
        .unwrap_err();
        assert!(
            err_badp.contains("invalid path dependency"),
            "got: {}",
            err_badp
        );

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn test_v036_git_lockfile_hashes_cached_tree_contents() {
        let base = std::env::temp_dir().join(format!(
            "izel_v036_git_tree_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let proj = base.join("proj");
        let cache = base.join("cache");
        let git_checkout = cache.join("git").join("depg-rev-deadbeefcafe");
        fs::create_dir_all(&proj).unwrap();
        fs::create_dir_all(git_checkout.join(".git")).unwrap();
        fs::write(
            git_checkout.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = https://example.com/depg.git\n",
        )
        .unwrap();
        fs::write(
            proj.join("Izel.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ndepg = { git = \"https://example.com/depg.git\", rev = \"deadbeefcafe\" }\n",
        )
        .unwrap();
        fs::write(
            git_checkout.join("lib.iz"),
            "open forge f() -> int { give 1 }\n",
        )
        .unwrap();

        let lock = generate_lockfile(&proj, Some(&cache)).unwrap();
        let meta_only = super::compute_git_sha256(
            "depg",
            "rev=deadbeefcafe",
            "git+https://example.com/depg.git#rev=deadbeefcafe",
        );
        let dep_pkg = lock.packages.iter().find(|p| p.name == "depg").unwrap();
        assert_ne!(dep_pkg.checksum.as_deref(), Some(meta_only.as_str()));
        fs::write(proj.join("Izel.lock"), render_lockfile(&lock)).unwrap();
        assert!(verify_project_lockfile(&proj, Some(&cache), true).is_ok());

        // Tampering with cached git checkout file must fail lockfile verification!
        fs::write(
            git_checkout.join("lib.iz"),
            "open forge f() -> int { give 999 }\n",
        )
        .unwrap();
        assert!(verify_project_lockfile(&proj, Some(&cache), true).is_err());

        // Exercise invalid name/version rejection and non-dir fallback in resolve_cached_git_dir
        assert!(super::resolve_cached_git_dir(
            Some(&cache),
            "../bad",
            "git+https://example.com/a.git",
            "1.0"
        )
        .is_none());
        assert!(super::resolve_cached_git_dir(
            Some(&cache),
            "depg",
            "git+https://example.com/a.git",
            "../bad"
        )
        .is_none());
        assert!(super::resolve_cached_git_dir(
            Some(&cache),
            "depg",
            "git+https://example.com/a.git",
            "tag=nonexistent"
        )
        .is_none());
        assert_eq!(
            super::compute_git_sha256_with_dir(
                "depg",
                "rev=deadbeefcafe",
                "git+https://example.com/depg.git#rev=deadbeefcafe",
                Some(&cache.join("missing"))
            )
            .unwrap(),
            meta_only
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked_sub = git_checkout.join("unreadable");
            fs::create_dir_all(&locked_sub).unwrap();
            fs::set_permissions(&locked_sub, fs::Permissions::from_mode(0o000)).unwrap();
            assert!(generate_lockfile(&proj, Some(&cache)).is_err());
            assert!(verify_project_lockfile(&proj, Some(&cache), true).is_err());
            fs::set_permissions(&locked_sub, fs::Permissions::from_mode(0o755)).unwrap();
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolve_cached_git_dir_prefers_canonical_hash_checkout() {
        let cache =
            std::env::temp_dir().join(format!("izel_lock_canon_git_{}", std::process::id()));
        let _ = fs::remove_dir_all(&cache);
        let canon = crate::resolve::git_cache_dir_for_source(
            &cache,
            "depg",
            "git+https://example.com/a.git",
        );
        fs::create_dir_all(&canon).unwrap();
        assert_eq!(
            super::resolve_cached_git_dir(
                Some(&cache),
                "depg",
                "git+https://example.com/a.git",
                "rev=1234567890ab",
            ),
            Some(canon)
        );
        let _ = fs::remove_dir_all(&cache);
    }

    #[cfg(unix)]
    #[test]
    fn verify_project_lockfile_rejects_broken_symlink_lockfile() {
        let dir =
            std::env::temp_dir().join(format!("izel_broken_lock_verify_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(dir.join("missing.lock"), dir.join("Izel.lock")).unwrap();
        let err = verify_project_lockfile(&dir, None, false).unwrap_err();
        assert!(err.contains("failed to read Izel.lock"));
        let manifest =
            crate::parse_manifest("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n").unwrap();
        let err2 = super::verify_project_lockfile_with_manifest(
            &dir,
            &manifest,
            &dir.join("Izel.lock"),
            None,
            false,
        )
        .unwrap_err();
        assert!(err2.contains("failed to read Izel.lock"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_v0520_resolve_cached_git_dir_rejects_symlink_git_parent() {
        let dir = std::env::temp_dir().join(format!("izel_pm_git_sym_{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("izel_pm_git_out_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(outside.join("foo-1.0.0")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("git")).unwrap();
        assert!(super::resolve_cached_git_dir(
            Some(&dir),
            "foo",
            "git+https://example.com/foo",
            "1.0.0"
        )
        .is_none());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn test_v0530_parse_quoted_escapes_and_symlink_cache_root() {
        assert_eq!(
            super::parse_quoted(r#""a\"b\\c\n\r\t""#),
            Some("a\"b\\c\n\r\t".to_string())
        );
        assert_eq!(super::parse_quoted(r#""dangling\"#), None);
        #[cfg(unix)]
        {
            let base = std::env::temp_dir().join(format!(
                "izel_lock_v0530_{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let real_cache = base.join("real_cache");
            let link_cache = base.join("link_cache");
            std::fs::create_dir_all(real_cache.join("git")).unwrap();
            std::os::unix::fs::symlink(&real_cache, &link_cache).unwrap();
            assert!(super::resolve_cached_git_dir(
                Some(&link_cache),
                "pkg",
                "https://example.com/pkg.git",
                "rev:abc"
            )
            .is_none());
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[test]
    fn test_v0540_lockfile_escape_trailing_garbage_and_symlink_archive_root() {
        use super::{parse_quoted, resolve_cached_archive, LockedPackage, Lockfile};
        let lock = Lockfile {
            version: 2,
            packages: vec![LockedPackage {
                name: "pkg".to_string(),
                version: "1.0.0".to_string(),
                source: Some("path+a\\b\"c\nd\re\tf".to_string()),
                checksum: Some("sha256:00".to_string()),
            }],
        };
        let rendered = render_lockfile(&lock);
        let reparsed = parse_lockfile(&rendered).unwrap();
        assert_eq!(
            reparsed.packages[0].source.as_deref(),
            Some("path+a\\b\"c\nd\re\tf")
        );

        assert_eq!(parse_quoted("\"foo\"bar"), None);
        assert!(parse_lockfile("version = 2\n[[package]]\nname = \"foo\"bar\n").is_err());

        #[cfg(unix)]
        {
            let base =
                std::env::temp_dir().join(format!("izel_v0540_arch_sym_{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            let real = base.join("real");
            let sym = base.join("sym");
            fs::create_dir_all(&real).unwrap();
            fs::write(real.join("foo-1.0.0.izpkg"), b"x").unwrap();
            std::os::unix::fs::symlink(&real, &sym).unwrap();
            assert!(resolve_cached_archive(Some(&sym), "foo", "1.0.0").is_none());
            let _ = fs::remove_dir_all(&base);
        }
    }

    #[test]
    fn test_v0550_lockfile_rejects_orphan_keys_and_escapes_control_chars() {
        // Non-existent cache root triggers the top-level symlink_metadata(dir) guard.
        let missing_root = std::env::temp_dir().join("izel_pm_v0550_nonexistent_cache_root");
        let _ = fs::remove_dir_all(&missing_root);
        assert!(super::resolve_cached_git_dir(
            Some(&missing_root),
            "demo",
            "https://example.com/a.git",
            "tag=v1.0.0"
        )
        .is_none());
        let file_root =
            std::env::temp_dir().join(format!("izel_pm_v0550_file_root_{}", std::process::id()));
        fs::write(&file_root, b"not a dir").unwrap();
        assert!(super::resolve_cached_git_dir(
            Some(&file_root),
            "demo",
            "https://example.com/a.git",
            "tag=v1.0.0"
        )
        .is_none());
        let _ = fs::remove_file(&file_root);

        let err = parse_lockfile("name = \"orphan\"\n").unwrap_err();
        assert!(err.contains("outside [[package]]"));
        let esc = super::escape_quoted("a\x00b\x1bc");
        assert_eq!(esc, r#"a\u0000b\u001bc"#);
    }

    #[test]
    fn test_v0560_lockfile_unicode_escape_and_section_scoped_version() {
        let content = "version = 1\n\n[[package]]\nname = \"a\\u001bb\"\nversion = \"1.0.0\"\n";
        let lf = parse_lockfile(content).unwrap();
        assert_eq!(lf.packages[0].name, "a\x1bb");
        assert!(parse_lockfile("[[package]]\nname = \"\\u12\"\nversion = \"1\"\n").is_err());
        assert!(parse_lockfile("[[package]]\nname = \"\\uZZZZ\"\nversion = \"1\"\n").is_err());
        assert!(parse_lockfile("[[package]]\nname = \"\\uD800\"\nversion = \"1\"\n").is_err());
        let err = parse_lockfile("[unknown]\nversion = 99\n").unwrap_err();
        assert!(err.contains("unknown section"));
    }

    #[test]
    fn test_v0570_lockfile_strict_escapes_dup_version_and_malformed_line() {
        assert_eq!(
            super::parse_quoted(r#""a\"b\\c\bd\fe\nf\rg\th""#),
            Some("a\"b\\c\x08d\x0ce\nf\rg\th".to_string())
        );
        assert_eq!(super::parse_quoted(r#""bad\x""#), None);
        assert!(parse_lockfile("version = 2\nversion = 2\n").is_err());
        assert!(parse_lockfile("version = 2\ngarbage_without_equals\n").is_err());
    }

    #[test]
    fn test_v0580_lockfile_rejects_duplicate_package_keys() {
        let dup = "version = 2\n[[package]]\nname = \"a\"\nname = \"b\"\n";
        let err = parse_lockfile(dup).unwrap_err();
        assert!(err.contains("duplicate 'name'"), "got: {err}");
    }

    #[test]
    fn test_v0590_lockfile_rejects_missing_name_or_version_on_mid_file_flush() {
        let missing_name =
            "version = 2\n[[package]]\nversion = \"1.0.0\"\n[[package]]\nname = \"b\"\nversion = \"1.0.0\"\n";
        assert!(parse_lockfile(missing_name).is_err());
        let missing_ver =
            "version = 2\n[[package]]\nname = \"a\"\n[[package]]\nname = \"b\"\nversion = \"1.0.0\"\n";
        assert!(parse_lockfile(missing_ver).is_err());
    }

    #[test]
    fn test_v0600_lockfile_comments_and_dup_packages() {
        // Trailing # comment on [[package]] header is accepted.
        let with_comment = r#"version = 1
[[package]] # dep
name = "a"
version = "1.0.0"
"#;
        let lf = super::parse_lockfile(with_comment).unwrap();
        assert_eq!(lf.packages.len(), 1);

        // Duplicate [[package]] entry rejected at EOF flush.
        let dup_eof = r#"version = 1
[[package]]
name = "a"
version = "1.0.0"
[[package]]
name = "a"
version = "1.0.0"
"#;
        assert!(super::parse_lockfile(dup_eof).is_err());

        // Duplicate [[package]] entry rejected at mid-file flush.
        let dup_mid = r#"version = 1
[[package]]
name = "a"
version = "1.0.0"
[[package]]
name = "a"
version = "1.0.0"
[[package]]
name = "b"
version = "1.0.0"
"#;
        assert!(super::parse_lockfile(dup_mid).is_err());
        // Two packages with the same name and different versions pass parse_lockfile
        // but must be rejected by verify_project_lockfile_content's duplicate-name check.
        let dup_name_content = r#"version = 2
[[package]]
name = "dup"
version = "1.0.0"
[[package]]
name = "dup"
version = "2.0.0"
"#;
        let tmp =
            std::env::temp_dir().join(format!("izel_v0600_dup_name_lock_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let manifest =
            crate::manifest::parse_manifest("[package]\nname = \"app\"\nversion = \"0.1.0\"\n")
                .unwrap();
        let err =
            super::verify_project_lockfile_content(&tmp, &manifest, dup_name_content, None, false)
                .unwrap_err();
        assert!(err.contains("duplicate"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v0620_lockfile_quoted_inline_comment() {
        assert_eq!(
            super::parse_quoted(r#""demo" # trailing comment"#),
            Some("demo".to_string())
        );
        assert_eq!(super::parse_quoted(r#""demo" trailing_garbage"#), None);
    }

    #[test]
    fn test_v0660_lockfile_rejects_unsupported_schema_version() {
        let raw = r#"version = 99
[[package]]
name = "a"
version = "1.0.0"
"#;
        let err = parse_lockfile(raw).unwrap_err();
        assert!(
            err.contains("unsupported") || err.contains("version"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_v0670_lockfile_requires_top_level_version() {
        let err = parse_lockfile("[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n").unwrap_err();
        assert!(
            err.contains("missing top-level 'version'"),
            "unexpected: {err}"
        );
    }
    #[test]
    fn test_v0790_resolve_cached_git_dir_allows_slash_ref_label() {
        let base = std::env::temp_dir().join(format!("izel_v0790_git_ref_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let git_root = base.join("git");
        std::fs::create_dir_all(&git_root).unwrap();
        let src = "https://example.com/org/repo.git";
        let canonical = crate::resolve::git_cache_dir_for_source(&base, "my_pkg", src);
        std::fs::create_dir_all(&canonical).unwrap();
        let found = super::resolve_cached_git_dir(Some(&base), "my_pkg", src, "branch=release/v1");
        assert_eq!(found, Some(canonical.clone()));
        let missing = super::resolve_cached_git_dir(
            Some(&base),
            "other_pkg",
            "https://example.com/org/other.git",
            "branch=release/v1",
        );
        assert_eq!(missing, None);
        assert_eq!(
            super::resolve_cached_git_dir(Some(&base), "my_pkg", src, "branch=../evil"),
            None
        );
        assert_eq!(
            super::resolve_cached_git_dir(Some(&base), "my_pkg", src, "HEAD"),
            Some(canonical.clone())
        );
        for bad_ref in [
            "",
            "branch=a\\b",
            "branch=a\0b",
            "/abs/ref",
            "trail/",
            "branch=foo//bar",
            "branch=main\n",
            "branch=foo.lock",
            "bogus=main",
            "unprefixed",
        ] {
            assert_eq!(
                super::resolve_cached_git_dir(Some(&base), "my_pkg", src, bad_ref),
                None
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v0800_find_cached_git_checkout_missing_git_subdir() {
        let dir = std::env::temp_dir().join(format!(
            "izel_v0800_missing_git_subdir_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(super::resolve_cached_git_dir(
            Some(&dir),
            "pkg",
            "git+https://example.com/pkg.git",
            "branch=main",
        )
        .is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0810_verify_lockfile_rejects_git_version_drift() {
        use super::{LockedPackage, Lockfile};
        let dir =
            std::env::temp_dir().join(format!("izel_v0810_git_ver_drift_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let manifest_str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ng = { git = \"https://example.com/g.git\", rev = \"deadbeefcafe\" }\n";
        let manifest_path = dir.join("Izel.toml");
        fs::write(&manifest_path, manifest_str).unwrap();
        let manifest = crate::manifest::parse_manifest(manifest_str).unwrap();
        let src = "git+https://example.com/g.git#rev=deadbeefcafe";
        let bad_lock = Lockfile {
            version: 2,
            packages: vec![
                LockedPackage {
                    name: "app".to_string(),
                    version: "0.1.0".to_string(),
                    source: Some("path+.".to_string()),
                    checksum: Some(crate::resolve::compute_package_checksum(
                        "app", "0.1.0", "path+.",
                    )),
                },
                LockedPackage {
                    name: "g".to_string(),
                    version: "branch:main".to_string(),
                    source: Some(src.to_string()),
                    checksum: Some(crate::resolve::compute_package_checksum(
                        "g",
                        "branch:main",
                        src,
                    )),
                },
            ],
        };
        let err = super::verify_project_lockfile_content(
            &dir,
            &manifest,
            &super::render_lockfile(&bad_lock),
            None,
            true,
        )
        .unwrap_err();
        assert!(
            err.contains("Izel.lock git version mismatch"),
            "unexpected error: {err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0910_resolve_cached_git_dir_verifies_legacy_remote_url() {
        let dir =
            std::env::temp_dir().join(format!("izel_v0910_git_legacy_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let legacy = dir.join("git").join("mypkg-tag-v1.0.0");
        fs::create_dir_all(legacy.join(".git")).unwrap();
        fs::write(
            legacy.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = https://example.com/a/mypkg.git\n",
        )
        .unwrap();
        let hit = super::resolve_cached_git_dir(
            Some(&dir),
            "mypkg",
            "git+https://example.com/a/mypkg.git",
            "tag=v1.0.0",
        );
        assert_eq!(hit.as_deref(), Some(legacy.as_path()));
        let miss = super::resolve_cached_git_dir(
            Some(&dir),
            "mypkg",
            "git+https://evil.example/a/mypkg.git",
            "tag=v1.0.0",
        );
        assert!(miss.is_none(), "mismatched legacy URL must be rejected");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0920_legacy_git_cache_fails_closed_and_scopes_origin() {
        let base = std::env::temp_dir().join(format!(
            "izel_v0920_git_cfg_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let legacy = base.join("git").join("dep-rev-abc123def456");
        fs::create_dir_all(&legacy).unwrap();
        // Missing .git/config must fail closed
        assert!(super::resolve_cached_git_dir(
            Some(&base),
            "dep",
            "git+https://example.com/dep.git#rev=abc123def456",
            "rev=abc123def456"
        )
        .is_none());

        // URL in a different remote section must NOT match [remote "origin"]
        fs::create_dir_all(legacy.join(".git")).unwrap();
        fs::write(
            legacy.join(".git").join("config"),
            "[remote \"upstream\"]\n\turl = https://example.com/dep.git\n[remote \"origin\"]\n\turl = https://evil.example/dep.git\n",
        )
        .unwrap();
        assert!(super::resolve_cached_git_dir(
            Some(&base),
            "dep",
            "git+https://example.com/dep.git#rev=abc123def456",
            "rev=abc123def456"
        )
        .is_none());

        // Compact url=... under [remote "origin"] must match
        fs::write(
            legacy.join(".git").join("config"),
            "[unclosed\n[remote \"origin\"]\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\turl_extra = ignored\n\turl=https://example.com/dep.git\n",
        )
        .unwrap();
        assert_eq!(
            super::resolve_cached_git_dir(
                Some(&base),
                "dep",
                "git+https://example.com/dep.git#rev=abc123def456",
                "rev=abc123def456"
            ),
            Some(legacy)
        );
        let _ = fs::remove_dir_all(&base);
    }
    #[test]
    fn test_v0930_git_config_parser_and_symlink_nofollow() {
        use super::{
            is_remote_origin_section, parse_git_origin_url, read_regular_file_nofollow,
            resolve_cached_git_dir, strip_git_config_comment,
        };
        let cfg = "\n[core]\n    repositoryformatversion = 0\n[REMOTE \"origin\"] # section comment\n    url = \"https://example.com/old.git\" ; inline comment\n    URL = \"https://example.com/new.git\" # effective url\n[remote \"upstream\"]\n    url = https://example.com/upstream.git\n[bare_section]\n    url = https://example.com/ignored.git\n";
        assert_eq!(
            parse_git_origin_url(cfg).as_deref(),
            Some("https://example.com/new.git")
        );
        assert_eq!(
            strip_git_config_comment("a = \"x\\\"#y\" # tail").trim(),
            "a = \"x\\\"#y\""
        );
        assert!(!is_remote_origin_section("[core]"));

        let root =
            std::env::temp_dir().join(format!("izel_v0930_git_symlink_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let legacy = root.join("git").join("demo-tag=v1");
        fs::create_dir_all(&legacy).unwrap();
        let outside = root.join("outside_cfg");
        fs::write(
            &outside,
            "[remote \"origin\"]\nurl = https://example.com/demo.git\n",
        )
        .unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let fake_git = root.join("fake_git");
            fs::create_dir_all(&fake_git).unwrap();
            symlink(&fake_git, legacy.join(".git")).unwrap();
            assert!(resolve_cached_git_dir(
                Some(&root),
                "demo",
                "tag=v1",
                "git+https://example.com/demo.git#v1"
            )
            .is_none());
            fs::remove_file(legacy.join(".git")).unwrap();

            fs::create_dir_all(legacy.join(".git")).unwrap();
            symlink(&outside, legacy.join(".git").join("config")).unwrap();
            assert!(resolve_cached_git_dir(
                Some(&root),
                "demo",
                "v1",
                "git+https://example.com/demo.git#v1"
            )
            .is_none());
            assert!(read_regular_file_nofollow(&legacy.join(".git").join("config")).is_err());
        }
        let _ = fs::remove_dir_all(&root);
        assert_eq!(
            strip_git_config_comment(r"url = C:\repo\path # trailing").trim(),
            r"url = C:\repo\path"
        );
        assert!(!is_remote_origin_section(r#"[branch "main"]"#));
        let cfg_bare_flag = r#"[remote "origin"]
	mirror
	url = https://example.com/a.git
"#;
        assert_eq!(
            parse_git_origin_url(cfg_bare_flag).as_deref(),
            Some("https://example.com/a.git")
        );
        #[cfg(unix)]
        {
            let leg_cache =
                std::env::temp_dir().join(format!("izel_v0930_leg_sym_{}", std::process::id()));
            let _ = fs::remove_dir_all(&leg_cache);
            fs::create_dir_all(&leg_cache).unwrap();
            assert!(read_regular_file_nofollow(&leg_cache.join("missing.cfg")).is_err());
            let bad_utf8 = leg_cache.join("bad_utf8.cfg");
            fs::write(&bad_utf8, [0xFFu8, 0xFEu8]).unwrap();
            assert!(read_regular_file_nofollow(&bad_utf8).is_err());
            let no_perm = leg_cache.join("no_perm.cfg");
            fs::write(&no_perm, "x").unwrap();
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&no_perm, fs::Permissions::from_mode(0o000)).unwrap();
            let _ = read_regular_file_nofollow(&no_perm);
            fs::set_permissions(&no_perm, fs::Permissions::from_mode(0o644)).unwrap();
            let _ = fs::remove_dir_all(&leg_cache);
            let leg_git = leg_cache.join("git").join("demo-tag-v1").join(".git");
            fs::create_dir_all(&leg_git).unwrap();
            let real_cfg = leg_cache.join("real_cfg.txt");
            fs::write(
                &real_cfg,
                r#"[remote "origin"]
	url = https://example.com/demo.git
"#,
            )
            .unwrap();
            std::os::unix::fs::symlink(&real_cfg, leg_git.join("config")).unwrap();
            assert!(resolve_cached_git_dir(
                Some(&leg_cache),
                "demo",
                "git+https://example.com/demo.git#tag=v1",
                "tag=v1"
            )
            .is_none());
            let _ = fs::remove_dir_all(&leg_cache);
        }

        // v0.94.0: reject [[remote "origin"]] and properly unescape git config values
        assert!(!is_remote_origin_section(r#"[[remote "origin"]]"#));
        assert!(!is_remote_origin_section(r#"remote "origin""#));
        assert_eq!(
            super::unescape_git_config_value(r#""https://example.com/a\b\n\t\"\\""#),
            "https://example.com/a\x08\n\t\"\\"
        );
        assert_eq!(
            super::unescape_git_config_value(r#"C:\repo\izel"#),
            r#"C:\repo\izel"#
        );
        assert_eq!(
            super::unescape_git_config_value("\"trailing\\"),
            "trailing\\"
        );
    }

    #[test]
    fn test_v0950_read_regular_file_nofollow_rejects_dir() {
        let dir = temp_dir("nofollow_dir");
        std::fs::create_dir_all(&dir).unwrap();
        let err = super::read_regular_file_nofollow(&dir).unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn v0960_git_config_read_capped_at_1mib() {
        let dir = std::env::temp_dir().join(format!("izel_pm_v0960_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let mut content = String::with_capacity(1024 * 1024 + 128);
        for _ in 0..(1024 * 64 + 8) {
            content.push_str("# 0123456789abcdef\n");
        }
        content.push_str("[remote \"origin\"]\n\turl = https://example.com/too-far.git\n");
        let cfg_path = dir.join(".git/config");
        std::fs::write(&cfg_path, content).unwrap();
        let err = super::read_regular_file_nofollow(&cfg_path)
            .expect_err("oversized .git/config must fail closed");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0970_lockfile_rejects_extraneous_package() {
        let tmp = std::env::temp_dir().join(format!("izel_v0970_extra_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let manifest =
            crate::manifest::parse_manifest("[package]\nname = \"app\"\nversion = \"0.1.0\"\n")
                .unwrap();
        let lock_content = "version = 2\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"path+.\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n\n[[package]]\nname = \"rogue\"\nversion = \"1.0.0\"\nsource = \"registry+https://registry.izel-lang.org\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        let err =
            super::verify_project_lockfile_content(&tmp, &manifest, lock_content, None, false)
                .unwrap_err();
        assert!(err.contains("extraneous package 'rogue'"), "got: {err}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v0970_lockfile_v2_missing_source_and_path_errors_in_workspace() {
        let tmp = std::env::temp_dir().join(format!("izel_v0970_ws_lock_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("Izel.toml"), "[workspace]\nmembers = []\n").unwrap();
        let manifest = crate::manifest::parse_manifest("[workspace]\nmembers = []\n").unwrap();

        // Missing source in v2 -> hits L852-858
        let no_src = "version = 2\n\n[[package]]\nname = \"p\"\nversion = \"0.1.0\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        let err = super::verify_project_lockfile_content(&tmp, &manifest, no_src, None, false)
            .unwrap_err();
        assert!(err.contains("missing a source"), "got: {err}");

        // path+../escape -> hits L874 Err
        let esc = "version = 2\n\n[[package]]\nname = \"p\"\nversion = \"0.1.0\"\nsource = \"path+../escape\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        assert!(super::verify_project_lockfile_content(&tmp, &manifest, esc, None, false).is_err());

        // path+no_such_dir -> hits L880 Err
        let miss = "version = 2\n\n[[package]]\nname = \"p\"\nversion = \"0.1.0\"\nsource = \"path+no_such_dir\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\n";
        assert!(
            super::verify_project_lockfile_content(&tmp, &manifest, miss, None, false).is_err()
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v0110_verify_with_manifest_optional_missing_lockfile_succeeds() {
        let tmp = std::env::temp_dir().join(format!("izel_v0110_opt_lock_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let manifest =
            crate::manifest::parse_manifest("[package]\nname = \"opt_app\"\nversion = \"0.1.0\"\n")
                .unwrap();
        let report = super::verify_project_lockfile_with_manifest(
            &tmp,
            &manifest,
            &tmp.join("Izel.lock"),
            None,
            false,
        )
        .expect("missing lockfile should succeed when require_lockfile is false");
        assert_eq!(report.verified_packages, 0);
        assert_eq!(report.lockfile_version, 0);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v01130_git_checkout_rejects_regular_file_dot_git() {
        let tmp =
            std::env::temp_dir().join(format!("izel_v01130_dotgit_file_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let checkout = tmp.join("git").join("myrepo-tag-v1.0.0");
        std::fs::create_dir_all(&checkout).unwrap();
        std::fs::write(checkout.join(".git"), "gitdir: /tmp/evil").unwrap();
        let source = "git+https://example.com/myrepo.git#tag=v1.0.0";
        let canonical = crate::resolve::git_cache_dir_for_source(&tmp, "myrepo", source);
        std::fs::create_dir_all(&canonical).unwrap();
        std::fs::write(canonical.join(".git"), "gitdir: /tmp/evil").unwrap();
        assert!(
            super::resolve_cached_git_dir(Some(&tmp), "myrepo", source, "tag=v1.0.0").is_none()
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
