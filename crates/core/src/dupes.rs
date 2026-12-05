//! Duplicate detection: group index entries by size, then confirm with a cheap
//! prefix hash and a full hash. Nothing here writes to disk — the report is a
//! suggestion, and deleting is still the job of the audited clean path.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::index::{Index, IndexError};
use crate::models::ScannedEntry;

/// Bytes read for the first confirmation pass. Big enough to reject files that
/// only share a size, small enough that a wrong candidate costs almost nothing.
const PREFIX_BYTES: u64 = 64 * 1024;

/// Files smaller than this are almost never worth deduplicating (and hashing
/// thousands of 3-byte files is pure overhead).
pub const DEFAULT_MIN_SIZE: u64 = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFile {
    pub path: String,
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub size: u64,
    pub hash: String,
    pub files: Vec<DuplicateFile>,
    /// Bytes that could be freed by keeping one copy.
    pub wasted_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateReport {
    pub groups: Vec<DuplicateGroup>,
    pub candidate_files: usize,
    pub hashed_full: usize,
    pub wasted_bytes: u64,
    /// True when more same-size candidates existed than `max_files`.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateOptions {
    pub min_size: u64,
    pub max_files: usize,
    pub max_groups: usize,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        Self {
            min_size: DEFAULT_MIN_SIZE,
            max_files: 20_000,
            max_groups: 200,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DupesError {
    #[error("index error: {0}")]
    Index(#[from] IndexError),
    #[error("scan {0} has no files")]
    EmptyScan(i64),
}

/// Groups files that are byte-for-byte identical.
///
/// The three passes keep IO proportional to real duplicates rather than to the
/// number of files: size bucket → 64 KiB prefix → full-file hash.
pub fn find_duplicates(
    index: &Index,
    scan_id: i64,
    options: &DuplicateOptions,
) -> Result<DuplicateReport, DupesError> {
    let candidates = index.duplicate_candidates(scan_id, options.min_size)?;
    let candidate_files: usize = candidates.iter().map(|bucket| bucket.files.len()).sum();
    let truncated = candidate_files > options.max_files;

    let mut report = DuplicateReport {
        candidate_files,
        truncated,
        ..DuplicateReport::default()
    };

    let mut checked = 0usize;
    for bucket in candidates {
        if checked >= options.max_files || report.groups.len() >= options.max_groups {
            report.truncated = true;
            break;
        }

        // Prefix pass: files that disagree in the first 64 KiB cannot be equal.
        let mut by_prefix: HashMap<Vec<u8>, Vec<&ScannedEntry>> = HashMap::new();
        for entry in &bucket.files {
            if checked >= options.max_files {
                break;
            }
            checked += 1;
            match hash_prefix(&entry.path) {
                Some(prefix) => by_prefix.entry(prefix).or_default().push(entry),
                None => continue,
            }
        }

        for (_, candidates) in by_prefix {
            if candidates.len() < 2 || report.groups.len() >= options.max_groups {
                continue;
            }

            let mut by_hash: HashMap<String, Vec<&ScannedEntry>> = HashMap::new();
            for entry in candidates {
                match hash_full(&entry.path) {
                    Some(hash) => {
                        report.hashed_full += 1;
                        by_hash.entry(hash).or_default().push(entry);
                    }
                    None => continue,
                }
            }

            for (hash, mut files) in by_hash {
                if files.len() < 2 {
                    continue;
                }

                files.sort_by(|left, right| left.path.cmp(&right.path));
                let size = files[0].size;
                let wasted = size.saturating_mul(files.len() as u64 - 1);

                report.groups.push(DuplicateGroup {
                    size,
                    hash,
                    files: files
                        .into_iter()
                        .map(|entry| DuplicateFile {
                            path: entry.path.to_string_lossy().into_owned(),
                            modified: entry.mtime,
                        })
                        .collect(),
                    wasted_bytes: wasted,
                });
                report.wasted_bytes += wasted;

                if report.groups.len() >= options.max_groups {
                    report.truncated = true;
                    break;
                }
            }
        }
    }

    report.groups.sort_by(|left, right| {
        right
            .wasted_bytes
            .cmp(&left.wasted_bytes)
            .then_with(|| left.files[0].path.cmp(&right.files[0].path))
    });

    Ok(report)
}

/// Hash of the first `PREFIX_BYTES` (or the whole file when smaller).
pub fn hash_prefix(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut buffer = vec![0u8; PREFIX_BYTES as usize];
    let mut reader = BufReader::new(&mut file);
    let mut total = 0usize;

    loop {
        match reader.read(&mut buffer[total..]) {
            Ok(0) => break,
            Ok(read) => {
                total += read;
                if total == buffer.len() {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }

    buffer.truncate(total);
    Some(blake3::hash(&buffer).as_bytes().to_vec())
}

/// Full-file hash, streamed so a 30 GiB ISO does not land in memory.
pub fn hash_full(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 256 * 1024];

    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                hasher.update(&buffer[..read]);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }

    Some(hasher.finalize().to_hex().to_string())
}

/// Re-reads the file position so callers can cheaply skip unchanged files; kept
/// here because the Tauri layer reuses it when a file grew since the scan.
pub fn seek_start(path: &Path) -> Option<()> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(0)).ok()?;
    Some(())
}
