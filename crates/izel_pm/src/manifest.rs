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

#[derive(Debug, Clone, PartialEq)]
pub enum Dependency {
    Version(String),
    Path(String),
}

/// Extract the quoted path value from an inline-table path dependency like `{ path = "../core" }`.
pub fn extract_path_from_dep(raw: &str) -> Option<String> {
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

    for part in parts {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        if k.trim() != "path" {
            continue;
        }
        let val = v.trim();
        let extracted = val
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))?;
        if extracted.is_empty() {
            return None;
        }
        return Some(extracted.to_string());
    }
    None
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

    // Parse line by line
    while !input.is_empty() {
        // Skip leading whitespace/newlines
        let _ = winnow::ascii::multispace0::<_, winnow::error::ContextError>.parse_next(input)?;
        if input.is_empty() {
            break;
        }

        // Skip # comment lines
        if input.starts_with('#') {
            let _ = take_till(0.., |c: char| c == '\n' || c == '\r').parse_next(input)?;
            continue;
        }

        // Is it an array-of-tables header like [[bin]]?
        if input.starts_with("[[") {
            let section: &str = delimited("[[", take_till(1.., ']'), "]]").parse_next(input)?;
            current_section = section;
            let _ =
                winnow::ascii::multispace0::<_, winnow::error::ContextError>.parse_next(input)?;
            continue;
        }

        // Is it a section header?
        if input.starts_with('[') {
            let section: &str = delimited('[', take_till(1.., ']'), ']').parse_next(input)?;
            current_section = section;
            let _ =
                winnow::ascii::multispace0::<_, winnow::error::ContextError>.parse_next(input)?;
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
            let mut in_quotes = false;
            let mut cut = key_value.1.len();
            for (idx, ch) in key_value.1.char_indices() {
                if ch == '"' {
                    in_quotes = !in_quotes;
                } else if ch == '#' && !in_quotes {
                    cut = idx;
                    break;
                }
            }
            &key_value.1[..cut]
        };
        let value = raw_val.trim().trim_matches('"');

        match current_section {
            "package" => {
                if key == "name" {
                    package.name = value.to_string();
                }
                if key == "version" {
                    package.version = value.to_string();
                }
            }
            "dependencies" => {
                // Only inline-table dependency values (`{ ... }`) with a `path` key are path deps.
                if value.trim().starts_with('{') && extract_path_from_dep(value).is_some() {
                    dependencies.insert(key.to_string(), Dependency::Path(value.to_string()));
                } else {
                    dependencies.insert(key.to_string(), Dependency::Version(value.to_string()));
                }
            }
            "registry" => {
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
            Some(&Dependency::Version("1.0.0".to_string()))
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
            Some(r#"foo\"bar"#.to_string())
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
}
