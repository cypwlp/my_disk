//! `mydisk-core`: scanning, path safety and the SQLite index.
//!
//! This crate has no UI and no Tauri dependency on purpose — it can be used from
//! the desktop shell, the CLI, or a test.

pub mod clean;
pub mod diff;
pub mod guard;
pub mod index;
pub mod models;
pub mod rules;
pub mod scan;

pub use clean::{apply, plan, trash_delete, CleanItem, CleanReport, SkippedItem};
pub use diff::{DiffReport, EntryChange};
pub use guard::{ensure_within, forbidden_reason, has_parent_escape, normalize, GuardError};
pub use index::{Index, IndexError};
pub use models::{
    EntryKind, ScanOptions, ScanOutcome, ScanProgress, ScanStatus, ScanStats, ScanSummary,
    ScannedEntry, SkippedPath,
};
pub use rules::{findings, rule_by_id, rule_roots, Finding, Risk, Rule, RULES};
pub use scan::{scan, scan_to_stats, Cancel, ScanError};
