use std::collections::HashMap;
use winnow::{
    ascii::space0,
    combinator::{delimited, separated_pair},
    token::take_till,
    ModalResult, Parser,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub package: PackageInfo,
    pub dependencies: HashMap<String, Dependency>,
    pub registry: RegistryConfig,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackageInfo {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegistryConfig {
    pub index: String,
    pub api: String,
    pub download: String,
}

impl Default for RegistryConfig {
    fn default() -> Self {
        Self {
            index: "https://registry.izel.dev/index".to_string(),
            api: "https://registry.izel.dev/api/v1".to_string(),
            download: "https://registry.izel.dev/crates".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDepSpec {
    pub url: String,
    pub tag: Option<String>,
    pub branch: Option<String>,
    pub rev: Option<String>,
}

impl GitDepSpec {
    pub fn ref_label(&self) -> String {
        if let Some(tag) = &self.tag {
            format!("tag={}", tag)
        } else if let Some(branch) = &self.branch {
            format!("branch={}", branch)
        } else if let Some(rev) = &self.rev {
            format!("rev={}", rev)
        } else {
            "HEAD".to_string()
        }
    }

    pub fn canonical_source(&self) -> String {
        format!("git+{}#{}", self.url, self.ref_label())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Dependency {
    Version(String),
    Path(String),
    Git(GitDepSpec),
}

fn split_inline_table_fields(raw: &str) -> Option<Vec<(String, String)>> {
    let trimmed = raw.trim();
    let inner = trimmed.strip_prefix('{')?.strip_suffix('}')?;
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in inner.char_indices() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else {
            match ch {
                '"' | '\'' => in_quote = Some(ch),
                ',' => {
                    parts.push(&inner[start..idx]);
                    start = idx + 1;
                }
                _ => {}
            }
        }
    }
    if in_quote.is_some() {
        return None;
    }
    parts.push(&inner[start..]);

    let mut out: Vec<(String, String)> = Vec::new();
    let total_parts = parts.len();
    for (idx, part) in parts.into_iter().enumerate() {
        if part.trim().is_empty() {
            if idx + 1 == total_parts {
                continue;
            }
            return None;
        }
        let (k, v) = part.split_once('=')?;
        let key = k.trim();
        if key.is_empty() || out.iter().any(|(ek, _)| ek == key) {
            return None;
        }
        let val = v.trim();
        if !(val.starts_with('"') || val.starts_with('\'')) {
            return None;
        }
        let extracted = unquote_manifest_value(val).ok()?;
        out.push((key.to_string(), extracted));
    }
    Some(out)
}

/// Extract a Git dependency specification from an inline table like
/// `{ git = "https://github.com/org/repo.git", tag = "v1.0.0" }`.
pub fn extract_git_from_dep(raw: &str) -> Option<GitDepSpec> {
    let fields = split_inline_table_fields(raw)?;
    let mut url: Option<String> = None;
    let mut tag: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut rev: Option<String> = None;
    for (k, v) in fields {
        let slot = match k.as_str() {
            "git" => &mut url,
            "tag" => &mut tag,
            "branch" => &mut branch,
            "rev" => &mut rev,
            _ => return None,
        };
        if v.is_empty() {
            return None;
        }
        *slot = Some(v);
    }
    let ref_count =
        usize::from(tag.is_some()) + usize::from(branch.is_some()) + usize::from(rev.is_some());
    if ref_count > 1 {
        return None;
    }
    let url = url?;
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    Some(GitDepSpec {
        url,
        tag,
        branch,
        rev,
    })
}

/// Extract the quoted path value from an inline-table path dependency like `{ path = "../core" }`.
pub fn extract_path_from_dep(raw: &str) -> Option<String> {
    let fields = split_inline_table_fields(raw)?;
    let mut path: Option<String> = None;
    for (k, v) in fields {
        if k != "path" || v.is_empty() {
            return None;
        }
        path = Some(v);
    }
    path
}

pub fn unquote_manifest_value(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('\'') {
        let Some(inner) = trimmed
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
        else {
            return Err("Unclosed single-quoted string in Izel.toml".to_string());
        };
        if inner.contains('\'') {
            return Err(
                "Unescaped single quote inside single-quoted string in Izel.toml".to_string(),
            );
        }
        return Ok(inner.to_string());
    }
    if trimmed.starts_with('"') {
        let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
            return Err("Unclosed double-quoted string in Izel.toml".to_string());
        };
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                let Some(esc) = chars.next() else {
                    return Err("Unterminated escape sequence in Izel.toml".to_string());
                };
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'b' => out.push('\x08'),
                    'f' => out.push('\x0c'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' | 'U' => {
                        let digits = if esc == 'u' { 4 } else { 8 };
                        let mut hex = String::with_capacity(digits);
                        for _ in 0..digits {
                            let Some(h) = chars.next() else {
                                return Err(format!(
                                    "Incomplete '\\{}' escape sequence in Izel.toml",
                                    esc
                                ));
                            };
                            hex.push(h);
                        }
                        let code = u32::from_str_radix(&hex, 16).map_err(|_| {
                            format!("Invalid hex digits '{}' in '\\{}' escape", hex, esc)
                        })?;
                        let ch = char::from_u32(code).ok_or_else(|| {
                            format!("Invalid Unicode scalar value U+{:04X} in Izel.toml", code)
                        })?;
                        out.push(ch);
                    }
                    other => {
                        return Err(format!("Unknown escape '\\{}' in Izel.toml", other));
                    }
                }
            } else if ch == '"' {
                return Err(
                    "Unescaped double quote inside double-quoted string in Izel.toml".to_string(),
                );
            } else {
                out.push(ch);
            }
        }
        return Ok(out);
    }
    Ok(trimmed.to_string())
}

pub fn parse_manifest(input: &str) -> Result<Manifest, String> {
    match manifest.parse(input) {
        Ok(m) => Ok(m),
        Err(e) => Err(format!("Failed to parse manifest: {:?}", e)),
    }
}

// TOML parser for Izel manifests using a focused key/value section grammar.
fn manifest(input: &mut &str) -> ModalResult<Manifest> {
    let mut package = PackageInfo {
        name: String::new(),
        version: String::new(),
    };
    let mut dependencies = HashMap::new();
    let mut registry = RegistryConfig::default();
    let mut current_section = "";
    let mut seen_pkg_keys: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut seen_reg_keys: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut seen_sections: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut seen_array_sections: std::collections::HashSet<&str> = std::collections::HashSet::new();

    // Parse line by line
    while !input.is_empty() {
        // Skip leading whitespace/newlines
        let _ = winnow::ascii::multispace0::<_, winnow::error::ContextError>.parse_next(input);
        if input.is_empty() {
            break;
        }

        // Skip # comment lines
        if input.starts_with('#') {
            let _ = take_till::<_, _, winnow::error::ContextError>(0.., |c: char| {
                c == '\n' || c == '\r'
            })
            .parse_next(input);
            continue;
        }

        // Is it an array-of-tables header like [[bin]]?
        if input.starts_with("[[") {
            let section: &str = delimited("[[", take_till(1.., ']'), "]]")
                .parse_next(input)?
                .trim();
            let end = input.find(['\n', '\r']).unwrap_or(input.len());
            let rest = &input[..end];
            *input = &input[end..];
            let rest_trimmed = rest.trim();
            let is_singleton = matches!(
                section,
                "package" | "dependencies" | "dev-dependencies" | "registry" | "workspace"
            );
            if section.is_empty()
                || section.contains('[')
                || is_singleton
                || seen_sections.contains(section)
                || (!rest_trimmed.is_empty() && !rest_trimmed.starts_with('#'))
            {
                return Err(winnow::error::ErrMode::Backtrack(
                    winnow::error::ContextError::new(),
                ));
            }
            seen_array_sections.insert(section);
            current_section = section;
            let _ = winnow::ascii::multispace0::<_, winnow::error::ContextError>.parse_next(input);
            continue;
        }

        // Is it a section header?
        if input.starts_with('[') {
            let section: &str = delimited('[', take_till(1.., ']'), ']')
                .parse_next(input)?
                .trim();
            let end = input.find(['\n', '\r']).unwrap_or(input.len());
            let rest = &input[..end];
            *input = &input[end..];
            let rest_trimmed = rest.trim();
            if section.is_empty()
                || section.contains('[')
                || (!rest_trimmed.is_empty() && !rest_trimmed.starts_with('#'))
                || seen_array_sections.contains(section)
                || !seen_sections.insert(section)
            {
                return Err(winnow::error::ErrMode::Backtrack(
                    winnow::error::ContextError::new(),
                ));
            }
            current_section = section;
            let _ = winnow::ascii::multispace0::<_, winnow::error::ContextError>.parse_next(input);
            continue;
        }

        // Key-value pair
        let key_value: (&str, &str) = separated_pair(
            take_till(1.., |c: char| c == '=' || c.is_whitespace()),
            delimited(space0, '=', space0),
            take_till(1.., |c: char| c == '\n' || c == '\r'),
        )
        .parse_next(input)?;

        let key = key_value.0.trim();
        let raw_val = {
            let mut in_double = false;
            let mut in_single = false;
            let mut escaped = false;
            let mut cut = key_value.1.len();
            for (idx, ch) in key_value.1.char_indices() {
                if escaped {
                    escaped = false;
                    continue;
                }
                if ch == '\\' && in_double {
                    escaped = true;
                } else if ch == '"' && !in_single {
                    in_double = !in_double;
                } else if ch == '\'' && !in_double {
                    in_single = !in_single;
                } else if ch == '#' && !in_double && !in_single {
                    cut = idx;
                    break;
                }
            }
            &key_value.1[..cut]
        };
        let value_owned = unquote_manifest_value(raw_val)
            .map_err(|_| winnow::error::ErrMode::Backtrack(winnow::error::ContextError::new()))?;
        let value = value_owned.as_str();

        match current_section {
            "package" => {
                if !seen_pkg_keys.insert(key) {
                    return Err(winnow::error::ErrMode::Backtrack(
                        winnow::error::ContextError::new(),
                    ));
                }
                if key == "name" {
                    package.name = value.to_string();
                }
                if key == "version" {
                    package.version = value.to_string();
                }
            }
            "dependencies" => {
                if dependencies.contains_key(key) {
                    return Err(winnow::error::ErrMode::Backtrack(
                        winnow::error::ContextError::new(),
                    ));
                }
                // Inline-table dependency values (`{ ... }`) support `path` and `git` dependencies.
                if raw_val.trim().starts_with('{') {
                    let Some(fields) = split_inline_table_fields(value) else {
                        return Err(winnow::error::ErrMode::Backtrack(
                            winnow::error::ContextError::new(),
                        ));
                    };
                    let has_path = fields.iter().any(|(k, _)| k == "path");
                    let has_git = fields
                        .iter()
                        .any(|(k, _)| matches!(k.as_str(), "git" | "tag" | "branch" | "rev"));
                    if has_path && has_git {
                        return Err(winnow::error::ErrMode::Backtrack(
                            winnow::error::ContextError::new(),
                        ));
                    }
                    if has_path {
                        if extract_path_from_dep(value).is_none() {
                            return Err(winnow::error::ErrMode::Backtrack(
                                winnow::error::ContextError::new(),
                            ));
                        }
                        dependencies.insert(key.to_string(), Dependency::Path(value.to_string()));
                    } else if has_git {
                        let Some(git_spec) = extract_git_from_dep(value) else {
                            return Err(winnow::error::ErrMode::Backtrack(
                                winnow::error::ContextError::new(),
                            ));
                        };
                        dependencies.insert(key.to_string(), Dependency::Git(git_spec));
                    } else if fields.len() == 1
                        && fields[0].0 == "version"
                        && !fields[0].1.is_empty()
                    {
                        dependencies
                            .insert(key.to_string(), Dependency::Version(fields[0].1.clone()));
                    } else {
                        return Err(winnow::error::ErrMode::Backtrack(
                            winnow::error::ContextError::new(),
                        ));
                    }
                } else {
                    dependencies.insert(key.to_string(), Dependency::Version(value.to_string()));
                }
            }
            "registry" => {
                if !seen_reg_keys.insert(key) {
                    return Err(winnow::error::ErrMode::Backtrack(
                        winnow::error::ContextError::new(),
                    ));
                }
                if key == "index" {
                    registry.index = value.to_string();
                }
                if key == "api" {
                    registry.api = value.to_string();
                }
                if key == "download" {
                    registry.download = value.to_string();
                }
            }
            _ => {}
        }
    }

    Ok(Manifest {
        package,
        dependencies,
        registry,
    })
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::{parse_manifest, Dependency};

    #[test]
    fn parse_manifest_uses_default_registry_when_section_absent() {
        let input = r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
std = "1.0.0"
"#;

        let manifest = parse_manifest(input).expect("manifest should parse");
        assert_eq!(manifest.registry.index, "https://registry.izel.dev/index");
        assert_eq!(manifest.registry.api, "https://registry.izel.dev/api/v1");
        assert_eq!(
            manifest.registry.download,
            "https://registry.izel.dev/crates"
        );
        assert_eq!(
            manifest.dependencies.get("std"),
            Some(&super::Dependency::Version("1.0.0".to_string()))
        );
    }

    #[test]
    fn parse_manifest_accepts_registry_overrides() {
        let input = r#"
[package]
name = "demo"
version = "0.1.0"

[registry]
index = "https://example.registry/index"
api = "https://example.registry/api/v1"
download = "https://example.registry/crates"

[dependencies]
std = "1.0.0"
"#;

        let manifest = parse_manifest(input).expect("manifest should parse");
        assert_eq!(manifest.registry.index, "https://example.registry/index");
        assert_eq!(manifest.registry.api, "https://example.registry/api/v1");
        assert_eq!(
            manifest.registry.download,
            "https://example.registry/crates"
        );
    }

    #[test]
    fn test_v0291_manifest_inline_table_and_toml_comments() {
        assert_eq!(
            super::extract_path_from_dep(r#"{ path = "foo\"bar" }"#),
            Some(r#"foo"bar"#.to_string())
        );
        assert_eq!(
            super::extract_path_from_dep(r#"{ path = "unterminated }"#),
            None
        );
        assert_eq!(
            super::extract_path_from_dep(r#"{ bare_token, path = "" }"#),
            None
        );

        let src = r#"
# full line comment
[package]
name = "demo" # inline comment
version = "0.1.0"

[[bin]]
name = "cli"
"#;
        let m = super::parse_manifest(src).expect("manifest should parse");
        assert_eq!(m.package.name, "demo");
        assert_eq!(m.package.version, "0.1.0");
    }

    #[test]
    fn parse_manifest_supports_git_dependencies_and_edge_cases() {
        use super::GitDepSpec;
        let input = r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
http_ext = { git = "https://github.com/VoxDroid/izel-http.git", tag = "v0.1.0" }
utils = { git = "https://github.com/VoxDroid/izel-utils.git", branch = "main" }
pinned = { git = "https://github.com/VoxDroid/izel-pinned.git", rev = "abc1234" }
head_dep = { git = "https://github.com/VoxDroid/izel-head.git" }
ver_dep = { version = "^1.2.3" }
"#;
        let manifest = parse_manifest(input).expect("manifest with git deps should parse");
        assert_eq!(
            manifest.dependencies.get("http_ext"),
            Some(&Dependency::Git(GitDepSpec {
                url: "https://github.com/VoxDroid/izel-http.git".to_string(),
                tag: Some("v0.1.0".to_string()),
                branch: None,
                rev: None,
            }))
        );
        assert_eq!(
            manifest.dependencies.get("utils"),
            Some(&Dependency::Git(GitDepSpec {
                url: "https://github.com/VoxDroid/izel-utils.git".to_string(),
                tag: None,
                branch: Some("main".to_string()),
                rev: None,
            }))
        );
        assert_eq!(
            manifest.dependencies.get("pinned"),
            Some(&Dependency::Git(GitDepSpec {
                url: "https://github.com/VoxDroid/izel-pinned.git".to_string(),
                tag: None,
                branch: None,
                rev: Some("abc1234".to_string()),
            }))
        );
        assert_eq!(
            manifest.dependencies.get("head_dep"),
            Some(&Dependency::Git(GitDepSpec {
                url: "https://github.com/VoxDroid/izel-head.git".to_string(),
                tag: None,
                branch: None,
                rev: None,
            }))
        );
        assert_eq!(
            manifest.dependencies.get("ver_dep"),
            Some(&super::Dependency::Version("^1.2.3".to_string()))
        );

        let s1 = GitDepSpec {
            url: "https://github.com/VoxDroid/izel-http.git".to_string(),
            tag: Some("v0.1.0".to_string()),
            branch: None,
            rev: None,
        };
        assert_eq!(s1.ref_label(), "tag=v0.1.0");
        assert_eq!(
            s1.canonical_source(),
            "git+https://github.com/VoxDroid/izel-http.git#tag=v0.1.0"
        );
        let s2 = GitDepSpec {
            url: "https://github.com/VoxDroid/izel-utils.git".to_string(),
            tag: None,
            branch: Some("main".to_string()),
            rev: None,
        };
        assert_eq!(s2.ref_label(), "branch=main");
        let s3 = GitDepSpec {
            url: "https://github.com/VoxDroid/izel-pinned.git".to_string(),
            tag: None,
            branch: None,
            rev: Some("abc1234".to_string()),
        };
        assert_eq!(s3.ref_label(), "rev=abc1234");
        let s4 = GitDepSpec {
            url: "https://github.com/VoxDroid/izel-head.git".to_string(),
            tag: None,
            branch: None,
            rev: None,
        };
        assert_eq!(s4.ref_label(), "HEAD");

        // Inline table edge cases: escaped quotes, unknown keys, missing '=', empty values, unclosed quotes, spaces in URL
        assert!(
            super::extract_git_from_dep(r#"{ git = "https://example.com/a\"b.git" }"#).is_some()
        );
        assert!(super::extract_git_from_dep(
            r#"{ git = "https://example.com/a.git", extra = "ignored", empty = "" }"#
        )
        .is_none());
        assert!(super::extract_git_from_dep(
            r#"{ git = "https://example.com/a.git", bare_token }"#
        )
        .is_none());
        assert!(super::extract_git_from_dep(r#"{ git = "unterminated }"#).is_none());
        assert!(
            super::extract_git_from_dep(r#"{ git = "https://example.com/has space.git" }"#)
                .is_none()
        );
        assert!(
            super::extract_git_from_dep(r#"{ git = 'https://example.com/single.git' }"#).is_some()
        );
        // Single-quoted strings with backslashes (q != '"')
        assert!(
            super::extract_git_from_dep(r#"{ git = 'https://example.com/a\b.git' }"#).is_some()
        );
        assert_eq!(
            super::extract_path_from_dep(r#"{ path = 'sub\dir' }"#).as_deref(),
            Some(r#"sub\dir"#)
        );
        // Key directly followed by '=' (no whitespace) and '#' inside quotes
        let parsed =
            parse_manifest("[package]\nname=\"demo#1\"\nversion=\"0.1.0\" # trailing comment\n")
                .unwrap();
        assert_eq!(parsed.package.name, "demo#1");
        assert_eq!(parsed.package.version, "0.1.0");
    }

    #[test]
    fn test_v0302_manifest_empty_and_inline() {
        let m = parse_manifest("").unwrap();
        assert!(m.package.name.is_empty());
        let _ = parse_manifest("[dependencies]\na = \"{unclosed\"\n");
    }

    #[test]
    fn wave7_manifest_unclosed_inline_table() {
        assert!(super::split_inline_table_fields("{ path = \"a\"").is_none());
        assert!(super::split_inline_table_fields("path = \"a\" }").is_none());
    }

    #[test]
    fn test_w11d_manifest_invalid_kv_line() {
        assert!(parse_manifest(
            "[package]
invalid_line_without_equals
"
        )
        .is_err());
    }

    #[test]
    fn test_v0540_manifest_comment_stripping_escapes_and_single_quotes() {
        let raw = "[package]\nname = \"a\\\"\\\\'#b\"\nversion = '1.0\\\"#0' # trailing comment\n";
        let m = parse_manifest(raw).unwrap();
        assert_eq!(m.package.name, r#"a"\'#b"#);
        assert_eq!(m.package.version, r##"1.0\"#0"##);
        assert!(super::unquote_manifest_value(r##""trail\""##).is_err());
        assert!(super::unquote_manifest_value(r##""bad\x""##).is_err());
        assert_eq!(
            super::unquote_manifest_value(r##""a\bb\fc\nd\re\tf""##).unwrap(),
            "a\x08b\x0cc\nd\re\tf"
        );
        assert!(super::unquote_manifest_value(r##""unclosed"##).is_err());
        assert!(super::unquote_manifest_value("'unclosed").is_err());
        assert!(parse_manifest("[package]\nname = \"unclosed\n").is_err());
    }

    #[test]
    fn test_v0580_unquote_rejects_interior_unescaped_quotes() {
        assert!(super::unquote_manifest_value("'a'b'").is_err());
        assert!(super::unquote_manifest_value(r#""a"b""#).is_err());
    }

    #[test]
    fn test_v0590_manifest_strict_headers_inline_and_duplicates() {
        // Inline-table & path unquoting rejects unquoted or malformed values
        assert!(super::extract_path_from_dep("{ path = unquoted }").is_none());
        assert!(super::extract_path_from_dep("{ path = \"a\"b\" }").is_none());
        assert!(super::extract_path_from_dep("{ path = \"a\"\"b\" }").is_none());
        assert!(super::extract_git_from_dep("{ git = unquoted }").is_none());
        assert!(super::extract_git_from_dep("{ git = \"a\"b\" }").is_none());
        assert!(super::extract_git_from_dep("{ git = \"a\"\"b\" }").is_none());
        // Section headers allow trailing comments, reject trailing garbage
        assert!(parse_manifest(
            "[package] # ok\nname = \"a\"\nversion = \"1.0.0\"\n[[bin]] # ok\n"
        )
        .is_ok());
        assert!(parse_manifest("[package] bogus\nname = \"a\"\nversion = \"1.0.0\"\n").is_err());
        assert!(
            parse_manifest("[[bin]] bogus\n[package]\nname = \"a\"\nversion = \"1.0.0\"\n")
                .is_err()
        );
        // Duplicate keys rejected in [package], [dependencies], and [registry]
        assert!(
            parse_manifest("[package]\nname = \"a\"\nname = \"b\"\nversion = \"1.0.0\"\n").is_err()
        );
        assert!(parse_manifest("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nfoo = \"1.0.0\"\nfoo = \"2.0.0\"\n").is_err());
        assert!(parse_manifest("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[registry]\nindex = \"a\"\nindex = \"b\"\n").is_err());
    }

    #[test]
    fn test_v0600_manifest_inline_table_and_dup_sections() {
        // Bare token without '=' rejected
        assert_eq!(
            super::extract_path_from_dep(r#"{ path = "../a", bogus }"#),
            None
        );
        // Duplicate inline-table key rejected
        assert_eq!(
            super::extract_path_from_dep(r#"{ path = "../a", path = "../b" }"#),
            None
        );
        // Empty key rejected
        assert_eq!(super::extract_path_from_dep(r#"{ = "../a" }"#), None);
        // Trailing comma accepted cleanly
        assert_eq!(
            super::extract_path_from_dep(r#"{ path = "../a", }"#),
            Some("../a".to_string())
        );
        // Duplicate [package] section rejected
        let dup_sec = r#"[package]
name = "a"
version = "1.0.0"
[package]
"#;
        assert!(super::parse_manifest(dup_sec).is_err());
    }

    #[test]
    fn test_v0620_manifest_trimmed_and_empty_array_table_header() {
        let trimmed = r#"[package]
name = "a"
version = "1.0.0"

[[ bin ]]
name = "cli"
path = "src/main.iz"
"#;
        assert!(super::parse_manifest(trimmed).is_ok());

        let empty_hdr = r#"[package]
name = "a"
version = "1.0.0"

[[   ]]
name = "bad"
"#;
        assert!(super::parse_manifest(empty_hdr).is_err());
    }

    #[test]
    fn test_v0630_manifest_empty_single_and_singleton_array_headers() {
        let empty_single = r#"[package]
name = "a"
version = "1.0.0"

[   ]
k = "v"
"#;
        assert!(super::parse_manifest(empty_single).is_err());

        for singleton in [
            "package",
            "dependencies",
            "dev-dependencies",
            "registry",
            "workspace",
        ] {
            let bad = format!(
                "[package]\nname = \"a\"\nversion = \"1.0.0\"\n\n[[{singleton}]]\nk = \"v\"\n"
            );
            assert!(
                super::parse_manifest(&bad).is_err(),
                "expected [[{singleton}]] to be rejected"
            );
        }
    }

    #[test]
    fn test_v0640_manifest_table_array_collision_brackets_and_empty_inline() {
        // [bin] followed by [[bin]] rejected
        assert!(super::parse_manifest(
            "[package]\nname = \"a\"\nversion = \"1.0.0\"\n[bin]\n[[bin]]\n"
        )
        .is_err());
        // [[bin]] followed by [bin] rejected
        assert!(super::parse_manifest(
            "[package]\nname = \"a\"\nversion = \"1.0.0\"\n[[bin]]\n[bin]\n"
        )
        .is_err());
        // Embedded '[' in [a[b] or [[a[b]] rejected
        assert!(
            super::parse_manifest("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[a[b]\n").is_err()
        );
        assert!(
            super::parse_manifest("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[[a[b]]\n")
                .is_err()
        );
        // Empty inline-table dependency values and duplicate keys rejected
        assert!(super::extract_path_from_dep(r#"{ path = "" }"#).is_none());
        assert!(super::extract_path_from_dep(r#"{ path = "", path = "../a" }"#).is_none());
        assert!(super::extract_git_from_dep(r#"{ git = "" }"#).is_none());
        assert!(
            super::extract_git_from_dep(r#"{ git = "https://example.com/a.git", tag = "" }"#)
                .is_none()
        );
        assert!(super::extract_git_from_dep(
            r#"{ git = "https://example.com/a.git", branch = "" }"#
        )
        .is_none());
        assert!(
            super::extract_git_from_dep(r#"{ git = "https://example.com/a.git", rev = "" }"#)
                .is_none()
        );
    }

    #[test]
    fn test_v0650_manifest_inline_table_strictness_and_git_ref_conflicts() {
        // Empty leading/middle comma segments rejected
        assert!(super::extract_path_from_dep(r#"{ , path = "../a" }"#).is_none());
        assert!(super::extract_path_from_dep(r#"{ path = "../a", , }"#).is_none());
        // Missing git URL in inline table rejected
        assert!(super::extract_git_from_dep(r#"{ tag = "v1" }"#).is_none());
        // Conflicting git ref selectors rejected
        assert!(super::extract_git_from_dep(
            r#"{ git = "https://example.com/a.git", tag = "v1", branch = "main" }"#
        )
        .is_none());
        assert!(super::extract_git_from_dep(
            r#"{ git = "https://example.com/a.git", branch = "main", rev = "abc" }"#
        )
        .is_none());
        // parse_manifest rejects malformed, empty, or combined path+git inline tables
        for bad in [
            r#"a = { path = "" }"#,
            r#"a = { git = "" }"#,
            r#"a = { path = "../a", git = "https://example.com/a.git" }"#,
            r#"a = { unclosed = "x""#,
        ] {
            let doc =
                format!("[package]\nname = \"p\"\nversion = \"1.0.0\"\n[dependencies]\n{bad}\n");
            assert!(
                super::parse_manifest(&doc).is_err(),
                "expected err for {bad}"
            );
        }
    }

    #[test]
    fn test_v0660_manifest_rejects_unknown_keys_in_git_and_path_inline_tables() {
        assert!(super::extract_git_from_dep(
            r#"{ git = "https://example.com/a.git", brench = "main" }"#
        )
        .is_none());
        assert!(super::extract_path_from_dep(r#"{ path = "../a", extra = "x" }"#).is_none());
        assert!(super::extract_path_from_dep(r#"{ path = "../a", path = "../b" }"#).is_none());
    }

    #[test]
    fn test_v0710_inline_table_version_and_invalid_keys() {
        let ok = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { version = \"1.2.3\" }\n";
        let m = super::parse_manifest(ok).expect("inline version table should parse");
        assert_eq!(
            m.dependencies.get("foo"),
            Some(&super::Dependency::Version("1.2.3".to_string()))
        );
        let bad_key = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { unknown = \"1.2.3\" }\n";
        assert!(super::parse_manifest(bad_key).is_err());
        let empty_ver = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { version = \"\" }\n";
        assert!(super::parse_manifest(empty_ver).is_err());
        assert!(parse_manifest("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nbad2 = { version = \"1.0.0\", extra = \"x\" }\n").is_err());
    }

    #[test]
    fn test_v0910_manifest_unicode_escapes() {
        let ok = "[package]\nname = \"\\u0041\\U0001F600\"\nversion = \"0.1.0\"\n";
        let m = super::parse_manifest(ok).expect("valid \\u and \\U escapes should parse");
        assert_eq!(m.package.name, "A\u{1F600}");

        let trunc = "[package]\nname = \"\\u12\"\nversion = \"0.1.0\"\n";
        assert!(super::parse_manifest(trunc).is_err());

        let bad_hex = "[package]\nname = \"\\uZZZZ\"\nversion = \"0.1.0\"\n";
        assert!(super::parse_manifest(bad_hex).is_err());

        let surrogate = "[package]\nname = \"\\uD800\"\nversion = \"0.1.0\"\n";
        assert!(super::parse_manifest(surrogate).is_err());
    }
}
