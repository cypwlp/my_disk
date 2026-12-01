//! Path safety. Nothing in this crate may delete or write without passing here
//! first; the rules are deliberately conservative and not user-overridable.

use std::path::{Component, Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GuardError {
    #[error("refusing to touch protected location: {0}")]
    Forbidden(String),
    #[error("path escapes the scan root: {0}")]
    OutsideRoot(String),
    #[error("path is relative: {0}")]
    Relative(String),
}

/// Lexical normalisation: removes `.` and resolves `..` without touching disk.
/// Used only to compare/display; never as the sole check before a destructive op.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// True when a *relative* path tries to climb out of its base.
pub fn has_parent_escape(path: &Path) -> bool {
    let mut depth: i32 = 0;
    for component in path.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            Component::RootDir | Component::Prefix(_) => return true,
            Component::CurDir => {}
        }
    }
    false
}

#[cfg(windows)]
const FORBIDDEN: &[&str] = &[
    r"C:\Windows",
    r"C:\Program Files",
    r"C:\Program Files (x86)",
    r"C:\ProgramData\Microsoft\Windows",
    r"C:\$Recycle.Bin",
    r"C:\System Volume Information",
    r"C:\Boot",
    r"C:\Recovery",
];

#[cfg(target_os = "macos")]
const FORBIDDEN: &[&str] = &[
    "/System",
    "/Library",
    "/bin",
    "/sbin",
    "/usr",
    "/etc",
    "/dev",
    "/private/var/db",
];

#[cfg(all(unix, not(target_os = "macos")))]
const FORBIDDEN: &[&str] = &[
    "/bin", "/sbin", "/usr", "/lib", "/lib64", "/boot", "/dev", "/proc", "/sys", "/etc", "/var/lib",
];

fn same_platform_path(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Returns the matching rule when `path` is inside (or equals) a protected root.
pub fn forbidden_reason(path: &Path) -> Option<&'static str> {
    let normalized = normalize(path);
    let candidate = normalized.to_string_lossy();
    FORBIDDEN
        .iter()
        .find(|rule| same_platform_path(&candidate, rule) || starts_with_dir(&candidate, rule))
        .copied()
}

fn starts_with_dir(candidate: &str, rule: &str) -> bool {
    if candidate.len() <= rule.len() {
        return false;
    }
    let (head, tail) = candidate.split_at(rule.len());
    let sep_ok = tail.starts_with('\\') || tail.starts_with('/');
    sep_ok && (if cfg!(windows) { head.eq_ignore_ascii_case(rule) } else { head == rule })
}

/// Re-checks the location right before a destructive operation. `root` and
/// `candidate` are canonicalised so a symlink swapped in after the scan cannot
/// redirect the delete outside the intended tree (TOCTOU).
pub fn ensure_within(root: &Path, candidate: &Path) -> Result<PathBuf, GuardError> {
    if !candidate.is_absolute() {
        return Err(GuardError::Relative(candidate.display().to_string()));
    }
    if let Some(reason) = forbidden_reason(candidate) {
        return Err(GuardError::Forbidden(reason.to_string()));
    }
    let root = root
        .canonicalize()
        .map_err(|_| GuardError::OutsideRoot(root.display().to_string()))?;
    let target = candidate
        .canonicalize()
        .map_err(|_| GuardError::OutsideRoot(candidate.display().to_string()))?;
    if target == root || target.starts_with(&root) {
        Ok(target)
    } else {
        Err(GuardError::OutsideRoot(candidate.display().to_string()))
    }
}
