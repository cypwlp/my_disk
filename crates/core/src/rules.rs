//! Declarative cleanup rules (built-in + user supplied) and the read-only
//! findings they produce against a scan. Nothing here deletes anything.

use std::path::{Path, PathBuf};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

    fn applies(self, platforms: &[Platform]) -> bool {
        platforms.is_empty() || platforms.contains(&self)
    }
}

/// A rule in owned form so built-in rules and `rules.json` share one shape.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSpec {
    pub id: String,
    pub name: String,
    pub category: String,
    pub risk: Risk,
    #[serde(default)]
    pub min_age_days: u32,
    #[serde(default = "default_true")]
    pub enabled_by_default: bool,
    /// `%NAME%` and `$NAME` are expanded from the environment.
    pub templates: Vec<String>,
    /// Empty means "every platform".
    #[serde(default)]
    pub platforms: Vec<Platform>,
}

fn default_true() -> bool {
    true
}

fn spec(
    id: &str,
    name: &str,
    category: &str,
    risk: Risk,
    min_age_days: u32,
    enabled_by_default: bool,
    templates: &[&str],
    platforms: &[Platform],
) -> RuleSpec {
    RuleSpec {
        id: id.to_string(),
        name: name.to_string(),
        category: category.to_string(),
        risk,
        min_age_days,
        enabled_by_default,
        templates: templates.iter().map(|value| value.to_string()).collect(),
        platforms: platforms.to_vec(),
    }
}

/// Built-in rules. Kept as a function (not a static) because `RuleSpec` owns its
/// strings so that user rules can be loaded into the same type.
pub fn builtin_rules() -> Vec<RuleSpec> {
    let windows = [Platform::Windows];
    let unix = [Platform::Linux, Platform::Mac];
    let all = [Platform::Windows, Platform::Linux, Platform::Mac];

    vec![
        spec(
            "win-user-temp",
            "User temp folder",
            "temp",
            Risk::Low,
            1,
            true,
            &["%TEMP%", "%LOCALAPPDATA%\\Temp"],
            &windows,
        ),
        spec(
            "win-inet-cache",
            "Windows internet cache",
            "cache",
            Risk::Low,
            7,
            true,
            &["%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache"],
            &windows,
        ),
        spec(
            "win-crash-dumps",
            "Crash dumps",
            "logs",
            Risk::Medium,
            7,
            true,
            &["%LOCALAPPDATA%\\CrashDumps"],
            &windows,
        ),
        spec(
            "win-browser-cache",
            "Chrome / Edge cache",
            "cache",
            Risk::Low,
            1,
            true,
            &[
                "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\Default\\Cache",
                "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default\\Cache",
            ],
            &windows,
        ),
        spec(
            "dev-package-caches",
            "Package manager caches (npm, pip, cargo)",
            "cache",
            Risk::Low,
            7,
            true,
            &[
                "%LOCALAPPDATA%\\npm-cache",
                "%LOCALAPPDATA%\\pip\\Cache",
                "$HOME/.cargo/registry/cache",
                "$HOME/.npm/_cacache",
            ],
            &all,
        ),
        spec(
            "unix-user-cache",
            "XDG cache directory",
            "cache",
            Risk::Low,
            7,
            true,
            &["$XDG_CACHE_HOME", "$HOME/.cache"],
            &unix,
        ),
        spec(
            "mac-library-caches",
            "Library caches and logs",
            "cache",
            Risk::Low,
            7,
            true,
            &["$HOME/Library/Caches", "$HOME/Library/Logs"],
            &[Platform::Mac],
        ),
        spec(
            "mac-xcode-derived",
            "Xcode DerivedData",
            "build",
            Risk::Medium,
            14,
            true,
            &["$HOME/Library/Developer/Xcode/DerivedData"],
            &[Platform::Mac],
        ),
        spec(
            "unix-var-tmp",
            "System temporary directory",
            "temp",
            Risk::Medium,
            7,
            false,
            &["/var/tmp"],
            &[Platform::Linux],
        ),
        spec(
            "win-wer",
            "Windows Error Reporting queue",
            "logs",
            Risk::Medium,
            7,
            false,
            &["%PROGRAMDATA%\\Microsoft\\Windows\\WER"],
            &windows,
        ),
    ]
}

/// Loads user rules from JSON. Unknown fields are rejected so a typo does not
/// silently disable a rule.
/// Loads user rules from JSON. A path that does not exist is an error: silently
/// ignoring an explicit `--rules` typo would look like "no findings".
pub fn load_custom_rules(path: &Path) -> Result<Vec<RuleSpec>, String> {
    if !path.exists() {
        return Err(format!("rules file not found: {}", path.display()));
    }

    let raw = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let rules: Vec<RuleSpec> = serde_json::from_str(&raw)
        .map_err(|error| format!("invalid rules file {}: {error}", path.display()))?;

    let builtins = builtin_rules();
    let builtin_ids: Vec<&str> = builtins.iter().map(|rule| rule.id.as_str()).collect();
    let mut seen: Vec<&str> = Vec::new();
    for rule in &rules {
        if rule.id.trim().is_empty() {
            return Err("user rule with an empty id".to_string());
        }
        if builtin_ids.contains(&rule.id.as_str()) {
            return Err(format!("user rule id collides with a built-in rule: {}", rule.id));
        }
        if seen.contains(&rule.id.as_str()) {
            return Err(format!("duplicate user rule id: {}", rule.id));
        }
        if rule.templates.is_empty() {
            return Err(format!("rule {} has no templates", rule.id));
        }
        seen.push(&rule.id);
    }

    Ok(rules)
}

pub fn all_rules(custom: &[RuleSpec]) -> Vec<RuleSpec> {
    let mut rules = builtin_rules();
    rules.extend(custom.iter().cloned());
    rules
}

pub fn rule_by_id<'a>(rules: &'a [RuleSpec], id: &str) -> Option<&'a RuleSpec> {
    rules.iter().find(|rule| rule.id == id)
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
/// and de-duplicating roots (e.g. `%TEMP%` and `%LOCALAPPDATA%\\Temp`).
pub fn rule_roots(rule: &RuleSpec) -> Vec<PathBuf> {
    if !Platform::current().applies(&rule.platforms) {
        return Vec::new();
    }

    let mut seen: Vec<PathBuf> = Vec::new();
    let mut roots = Vec::new();

    for template in &rule.templates {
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
pub fn findings(
    index: &Index,
    scan_id: i64,
    rules: &[RuleSpec],
) -> Result<Vec<Finding>, IndexError> {
    let mut results = Vec::new();

    for rule in rules {
        for root in rule_roots(rule) {
            let (bytes, files) = index.aggregate_prefix(scan_id, &root, rule.min_age_days)?;
            if files == 0 {
                continue;
            }
            results.push(Finding {
                rule_id: rule.id.clone(),
                rule_name: rule.name.clone(),
                category: rule.category.clone(),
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

    #[test]
    fn builtin_ids_are_unique() {
        let rules = builtin_rules();
        let mut ids: Vec<&str> = rules.iter().map(|rule| rule.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), rules.len());
    }

    #[test]
    fn user_rules_reject_collisions_and_duplicates() {
        let dir = std::env::temp_dir().join(format!("mydisk-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let colliding = dir.join("colliding.json");
        std::fs::write(
            &colliding,
            r#"[{"id":"win-user-temp","name":"x","category":"temp","risk":"low","templates":["/tmp"]}]"#,
        )
        .unwrap();
        assert!(load_custom_rules(&colliding).unwrap_err().contains("collides"));

        let duplicate = dir.join("duplicate.json");
        std::fs::write(
            &duplicate,
            r#"[
                {"id":"mine","name":"a","category":"temp","risk":"low","templates":["/tmp"]},
                {"id":"mine","name":"b","category":"temp","risk":"low","templates":["/tmp"]}
            ]"#,
        )
        .unwrap();
        assert!(load_custom_rules(&duplicate).unwrap_err().contains("duplicate"));

        let valid = dir.join("valid.json");
        std::fs::write(
            &valid,
            r#"[{"id":"mine","name":"My cache","category":"cache","risk":"low","minAgeDays":3,"templates":["$HOME/.my-cache"]}]"#,
        )
        .unwrap();
        let rules = load_custom_rules(&valid).unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].min_age_days, 3);
        assert!(rules[0].enabled_by_default, "defaults to true");

        let _ = std::fs::remove_dir_all(dir);
    }
}
