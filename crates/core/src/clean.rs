//! Deletion with guard rails. The deleter is injected so tests never touch the
//! real recycle bin, and every path is re-checked against its rule root right
//! before it is removed (TOCTOU: the scan happened minutes ago).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::guard;
use crate::index::{Index, IndexError};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanItem {
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedItem {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanReport {
    pub dry_run: bool,
    pub deleted_files: u64,
    pub deleted_bytes: u64,
    pub skipped: Vec<SkippedItem>,
}

/// Lists the files a rule would remove. Read-only.
pub fn plan(
    index: &Index,
    scan_id: i64,
    root: &Path,
    min_age_days: u32,
    limit: usize,
) -> Result<Vec<CleanItem>, IndexError> {
    Ok(index
        .files_under(scan_id, root, min_age_days, limit)?
        .into_iter()
        .map(|entry| CleanItem {
            path: entry.path,
            bytes: entry.size,
        })
        .collect())
}

/// Applies a plan. With `dry_run` nothing is touched and the counts describe
/// what would have been removed.
pub fn apply<F>(root: &Path, items: &[CleanItem], dry_run: bool, mut delete: F) -> CleanReport
where
    F: FnMut(&Path) -> Result<(), String>,
{
    let mut report = CleanReport {
        dry_run,
        ..CleanReport::default()
    };

    for item in items {
        if !item.path.exists() {
            report.skipped.push(SkippedItem {
                path: item.path.clone(),
                reason: "no longer exists (changed since the scan)".to_string(),
            });
            continue;
        }

        if let Err(error) = guard::ensure_within(root, &item.path) {
            report.skipped.push(SkippedItem {
                path: item.path.clone(),
                reason: error.to_string(),
            });
            continue;
        }

        if dry_run {
            report.deleted_files += 1;
            report.deleted_bytes += item.bytes;
            continue;
        }

        match delete(&item.path) {
            Ok(()) => {
                report.deleted_files += 1;
                report.deleted_bytes += item.bytes;
            }
            Err(reason) => report.skipped.push(SkippedItem {
                path: item.path.clone(),
                reason,
            }),
        }
    }

    report
}

/// Production deleter: the OS recycle bin / trash, so everything is recoverable.
pub fn trash_delete(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|error| error.to_string())
}

fn permanent_delete(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeleteMode {
    /// Recoverable: the OS trash.
    Trash,
    /// Irreversible; callers must confirm before reaching this.
    Permanent,
}

/// Returns the deleter for a mode, so callers never pick a raw filesystem call.
pub fn deleter_for(mode: DeleteMode) -> impl FnMut(&Path) -> Result<(), String> {
    move |path| match mode {
        DeleteMode::Trash => trash_delete(path),
        DeleteMode::Permanent => permanent_delete(path),
    }
}
