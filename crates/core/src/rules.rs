//! Declarative cleanup rules and the findings they produce against a scan.
//!
//! Nothing here deletes anything: rules only describe *where* junk lives, and
//! findings are read-only aggregates from the index. Deletion lives in
//! [`crate::clean`] and is always explicit.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::index::{Index, IndexError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Windows,
    Linux,
    Mac,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub risk: Risk,
    pub min_age_days: u32,
    pub enabled_by_default: bool,
    /// `%NAME%` and `$NAME` are expanded from the environment.
    pub templates: &'static [&'static str],
    pub platforms: &'static [Platform],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub rule_id: String,
    pub rule_name: String,
    pub category: String,
    pub risk: Risk,
    pub root: PathBuf,
    pub bytes: u64,
    pub files: u64,
    pub min_age_days: u32,
    pub enabled_by_default: bool,
}

const WIN: &[Platform] = &[Platform::Windows];
const UNIX: &[Platform] = &[Platform::Linux, Platform::Mac];

pub const RULES: &[Rule] = &[
    Rule {
        id: "win-user-temp",
        name: "User temp folder",
        category: "temp",
        risk: Risk::Low,
        min_age_days: 1,
        enabled_by_default: true,
        templates: &["%TEMP%", "%LOCALAPPDATA%\\Temp"],
        platforms: WIN,
    },
    Rule {
        id: "win-inet-cache",
        name: "Windows internet cache",
        category: "cache",
        risk: Risk::Low,
        min_age_days: 7,
        enabled_by_default: true,
        templates: &["%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache"],
        platforms: WIN,
    },
    Rule {
        id: "win-crash-dumps",
        name: "Crash dumps",
        category: "logs",
        risk: Risk::Medium,
        min_age_days: 7,
        enabled_by_default: true,
        templates: &["%LOCALAPPDATA%\\CrashDumps"],
        platforms: WIN,
    },
    Rule {
        id: "win-browser-cache",
        name: "Chrome / Edge cache",
        category: "cache",
        risk: Risk::Low,
        min_age_days: 1,
        enabled_by_default: true,
        templates: &[
            "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\Default\\Cache",
            "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Cache",
        ],
        platforms: WIN,
    },
    Rule {
        id: "dev-package-caches",
        name: "Package manager caches (npm, pip, cargo)",
        category: "cache",
        risk: Risk::Low,
        min_age_days: 7,
        enabled_by_default: true,
        templates: &[
            "%LOCALAPPDATA%\\npm-cache",
            "%LOCALAPPDATA%\\pip\\Cache",
            "$HOME/.cargo/registry/cache",
            "$HOME/.npm/_cacache",
        ],
        platforms: &[Platform::Windows, Platform::Linux, Platform::Mac],
    },
    Rule {
        id: "unix-user-cache",
        name: "XDG cache directory",
        category: "cache",
        risk: Risk::Low,
        min_age_days: 7,
        enabled_by_default: true,
        templates: &["$XDG_CACHE_HOME", "$HOME/.cache"],
        platforms: UNIX,
    },
    Rule {
        id: "mac-library-caches",
        name: "Library caches and logs",
        category: "cache",
        risk: Risk::Low,
        min_age_days: 7,
        enabled_by_default: true,
        templates: &["$HOME/Library/Caches", "$HOME/Library/Logs"],
        platforms: &[Platform::Mac],
    },
    Rule {
        id: "mac-xcode-derived",
        name: "Xcode DerivedData",
        category: "build",
        risk: Risk::Medium,
        min_age_days: 14,
        enabled_by_default: true,
        templates: &["$HOME/Library/Developer/Xcode/DerivedData"],
        platforms: &[Platform::Mac],
    },
    Rule {
        id: "unix-var-tmp",
        name: "System temporary directory",
        category: "temp",
        risk: Risk::Medium,
        min_age_days: 7,
        enabled_by_default: false,
        templates: &["/var/tmp"],
        platforms: &[Platform::Linux],
    },
    Rule {
        id: "win-wer",
        name: "Windows Error Reporting queue",
        category: "logs",
        risk: Risk::Medium,
        min_age_days: 7,
        enabled_by_default: false,
        templates: &["%PROGRAMDATA%\\Microsoft\\Windows\\WER"],
        platforms: WIN,
    },
];

/// Expands `%NAME%` and `$NAME`; returns `None` when a variable is missing.
pub fn expand_template(template: &str) -> Option<PathBuf> {
    let mut expanded = String::with_capacity(template.len());
    let chars: Vec<char> = template.chars().collect();
    let mut index = 0;

    while index < chars.len() {
        match chars[index] {
            '%' => {
                let rest: String = chars[index + 1..].iter().collect();
                let end = rest.find('%')?;
                let name: String = rest[..end].to_string();
                expanded.push_str(&std::env::var(&name).ok()?);
                index += end + 2;
            }
            '$' => {
                let rest: String = chars[index + 1..].iter().collect();
                let end = rest
                    .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                    .unwrap_or(rest.len());
                if end == 0 {
                    expanded.push('$');
                    index += 1;
                    continue;
                }
                let name: String = rest[..end].to_string();
                expanded.push_str(&std::env::var(&name).ok()?);
                index += end + 1;
            }
            other => {
                expanded.push(other);
                index += 1;
            }
        }
    }

    Some(PathBuf::from(expanded))
}

/// Expands a rule for the current machine, dropping templates that do not exist
/// and de-duplicating roots (e.g. `%TEMP%` and `%LOCALAPPDATA%\Temp` are often
/// the same directory).
pub fn rule_roots(rule: &Rule) -> Vec<PathBuf> {
    if !rule.platforms.contains(&Platform::current()) {
        return Vec::new();
    }

    let mut seen: Vec<PathBuf> = Vec::new();
    let mut roots = Vec::new();

    for template in rule.templates {
        let Some(path) = expand_template(template) else {
            continue;
        };
        if !path.is_dir() {
            continue;
        }
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        roots.push(path);
    }

    roots
}

/// Read-only: aggregates the index for every rule root.
pub fn findings(index: &Index, scan_id: i64) -> Result<Vec<Finding>, IndexError> {
    let mut results = Vec::new();

    for rule in RULES {
        for root in rule_roots(rule) {
            let (bytes, files) = index.aggregate_prefix(scan_id, &root, rule.min_age_days)?;
            if files == 0 {
                continue;
            }
            results.push(Finding {
                rule_id: rule.id.to_string(),
                rule_name: rule.name.to_string(),
                category: rule.category.to_string(),
                risk: rule.risk,
                root,
                bytes,
                files,
                min_age_days: rule.min_age_days,
                enabled_by_default: rule.enabled_by_default,
            });
        }
    }

    results.sort_by(|left, right| right.bytes.cmp(&left.bytes));
    Ok(results)
}

pub fn rule_by_id(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.id == id)
}

/// Escapes `%`, `_` and the escape character itself (`!`). Backslash is left
/// alone: it is a normal path character on Windows, and using it as the SQL
/// escape character made SQLite see an empty ESCAPE string.
pub fn escape_like(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    for character in value.chars() {
        if matches!(character, '!' | '%' | '_') {
            escaped.push('!');
        }
        escaped.push(character);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_percent_and_dollar_variables() {
        std::env::set_var("MYDISK_TEST_DIR", "/tmp/mydisk");
        assert_eq!(
            expand_template("%MYDISK_TEST_DIR%/cache").unwrap(),
            PathBuf::from("/tmp/mydisk/cache")
        );
        assert_eq!(
            expand_template("$MYDISK_TEST_DIR/other").unwrap(),
            PathBuf::from("/tmp/mydisk/other")
        );
        assert!(expand_template("%MYDISK_DEFINITELY_MISSING%/x").is_none());
    }

    #[test]
    fn escapes_like_wildcards() {
        assert_eq!(escape_like(r"C:\a_b%c"), r"C:\a!_b!%c");
    }
}
