//! Parallel, cancellable directory walker.
//!
//! The walker never aborts on an unreadable entry: it records the failure in
//! [`ScanStats::skipped`] and keeps going, and it never follows symlinks unless
//! explicitly asked to.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use thiserror::Error;

use crate::models::{
    EntryKind, ScanOptions, ScanOutcome, ScanProgress, ScanStats, ScannedEntry, SkippedPath,
};

/// Checks for a cancel request; cheap enough to poll per entry.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("scan root does not exist: {0}")]
    NotFound(String),
    #[error("scan root is not a directory: {0}")]
    NotADirectory(String),
}

#[derive(Debug, Default)]
struct DirAgg {
    size: u64,
    mtime: Option<i64>,
}

/// Walks `options.root`, calling `on_batch` with file/symlink rows as they fill
/// up (never holding the whole tree in memory) and `on_progress` at most every
/// 150 ms. Returns the aggregate stats and the directory rows.
pub fn scan<FB, FP>(
    options: &ScanOptions,
    cancel: &Cancel,
    mut on_batch: FB,
    mut on_progress: FP,
) -> Result<ScanOutcome, ScanError>
where
    FB: FnMut(&[ScannedEntry]),
    FP: FnMut(&ScanProgress),
{
    let started = Instant::now();
    let root = options.root.as_path();

    let metadata = std::fs::metadata(root)
        .map_err(|_| ScanError::NotFound(root.display().to_string()))?;
    if !metadata.is_dir() {
        return Err(ScanError::NotADirectory(root.display().to_string()));
    }

    let mut stats = ScanStats::default();
    let mut dirs: HashMap<PathBuf, DirAgg> = HashMap::new();
    dirs.insert(root.to_path_buf(), DirAgg::default());

    let batch_size = options.batch_size.max(1);
    let mut batch: Vec<ScannedEntry> = Vec::with_capacity(batch_size.min(65_536));
    let mut last_emit = Instant::now();

    let mut walk = jwalk::WalkDir::new(root)
        .follow_links(options.follow_links)
        .skip_hidden(false);
    if options.threads > 0 {
        walk = walk.parallelism(jwalk::Parallelism::RayonNewPool(options.threads));
    }

    for entry in walk {
        if cancel.is_cancelled() {
            stats.cancelled = true;
            break;
        }

        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                stats.skipped.push(SkippedPath {
                    path: String::new(),
                    reason: err.to_string(),
                });
                continue;
            }
        };

        let path = entry.path();
        let file_type = entry.file_type();

        let kind = if file_type.is_symlink() {
            EntryKind::Symlink
        } else if file_type.is_dir() {
            EntryKind::Dir
        } else if file_type.is_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        };

        // `metadata()` is a stat syscall per entry; directories and symlinks do
        // not need one (directory sizes are aggregated, links are not followed).
        let meta = if kind == EntryKind::File {
            match entry.metadata() {
                Ok(meta) => Some(meta),
                Err(err) => {
                    stats.skipped.push(SkippedPath {
                        path: path.display().to_string(),
                        reason: err.to_string(),
                    });
                    continue;
                }
            }
        } else {
            None
        };

        let mtime = meta
            .as_ref()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_secs() as i64);
        let size = meta.as_ref().map(|meta| meta.len()).unwrap_or(0);

        let parent = path.parent().map(PathBuf::from).unwrap_or_else(|| root.to_path_buf());
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());

        match kind {
            EntryKind::Dir => {
                stats.dirs += 1;
                dirs.entry(path.clone()).or_insert(DirAgg { size: 0, mtime });
            }
            EntryKind::File => {
                stats.files += 1;
                stats.bytes += size;
                add_to_ancestors(&mut dirs, root, &path, size);

                batch.push(ScannedEntry {
                    path,
                    parent,
                    name,
                    kind,
                    size,
                    mtime,
                });
            }
            EntryKind::Symlink => {
                stats.symlinks += 1;
                batch.push(ScannedEntry {
                    path,
                    parent,
                    name,
                    kind,
                    size: 0,
                    mtime,
                });
            }
            EntryKind::Other => {}
        }

        if batch.len() >= batch_size {
            on_batch(&batch);
            batch.clear();
        }

        if last_emit.elapsed() >= Duration::from_millis(150) {
            on_progress(&ScanProgress {
                seen: stats.files + stats.dirs + stats.symlinks,
                bytes: stats.bytes,
                current: String::new(),
            });
            last_emit = Instant::now();
        }
    }

    if !batch.is_empty() {
        on_batch(&batch);
    }

    stats.elapsed_ms = started.elapsed().as_millis() as u64;
    on_progress(&ScanProgress {
        seen: stats.files + stats.dirs + stats.symlinks,
        bytes: stats.bytes,
        current: String::new(),
    });

    let mut dir_rows: Vec<ScannedEntry> = dirs
        .into_iter()
        .map(|(path, agg)| {
            let parent = path
                .parent()
                .map(PathBuf::from)
                .filter(|parent| parent.starts_with(root))
                .unwrap_or_else(|| path.clone());
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            ScannedEntry {
                path,
                parent,
                name,
                kind: EntryKind::Dir,
                size: agg.size,
                mtime: agg.mtime,
            }
        })
        .collect();
    dir_rows.sort_by(|a, b| a.path.cmp(&b.path));

    Ok(ScanOutcome {
        stats,
        dirs: dir_rows,
    })
}

fn add_to_ancestors(dirs: &mut HashMap<PathBuf, DirAgg>, root: &std::path::Path, path: &std::path::Path, size: u64) {
    let mut current = path.parent();
    while let Some(dir) = current {
        if !dir.starts_with(root) {
            break;
        }
        if let Some(agg) = dirs.get_mut(dir) {
            agg.size = agg.size.saturating_add(size);
        }
        current = dir.parent();
    }
}

/// Small helper for callers that only care about the totals.
pub fn scan_to_stats(options: &ScanOptions, cancel: &Cancel) -> Result<ScanOutcome, ScanError> {
    scan(options, cancel, |_| {}, |_| {})
}
