//! `mydisk-core`: scanning, path safety and the SQLite index.
//!
//! This crate has no UI and no Tauri dependency on purpose — it can be used from
//! the desktop shell, the CLI, or a test.

pub mod clean;
pub mod diff;
pub mod dupes;
pub mod guard;
pub mod index;
pub mod models;
pub mod rules;
pub mod scan;

pub use clean::{
    apply, deleter_for, plan, trash_delete, CleanItem, CleanReport, DeleteMode, SkippedItem,
};
pub use diff::{DiffReport, EntryChange};
pub use dupes::{
    find_duplicates, plan_cleanup, DuplicateFile, DuplicateGroup, DuplicateOptions, DuplicatePlan,
    DuplicateReport, DupesError, KeepStrategy, DEFAULT_EXCLUDES, DEFAULT_MIN_SIZE,
};
pub use guard::{ensure_within, forbidden_reason, has_parent_escape, normalize, GuardError};
pub use index::{Index, IndexError, SizeBucket};
pub use models::{
    EntryKind, ScanOptions, ScanOutcome, ScanProgress, ScanStatus, ScanStats, ScanSummary,
    ScannedEntry, SkippedPath,
};
pub use rules::{
    all_rules, builtin_rules, findings, load_custom_rules, rule_by_id, rule_roots, Finding, Platform,
    Risk, RuleSpec,
};
pub use scan::{scan, scan_to_stats, Cancel, ScanError};
