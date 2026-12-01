use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mydisk_core::{
    apply, plan, scan, Cancel, CleanItem, Index, ScanOptions, ScanStatus, ScannedEntry,
};

struct TempTree {
    root: PathBuf,
    trash: PathBuf,
}

impl TempTree {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("mydisk-clean-{tag}-{}-{nanos}", std::process::id()));
        let root = base.join("root");
        let trash = base.join("trash");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&trash).unwrap();
        Self { root, trash }
    }

    fn file(&self, relative: &str, bytes: usize) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, vec![b'x'; bytes]).unwrap();
        path
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.root.parent().unwrap());
    }
}

fn scan_into(index: &mut Index, root: &Path) -> i64 {
    let scan_id = index.begin_scan(root, "{}").unwrap();
    let outcome = scan(
        &ScanOptions::new(root),
        &Cancel::new(),
        |batch| index.write_entries(scan_id, batch).unwrap(),
        |_| {},
    )
    .unwrap();
    index.write_entries(scan_id, &outcome.dirs).unwrap();
    index
        .finish_scan(scan_id, ScanStatus::Done, &outcome.stats)
        .unwrap();
    scan_id
}

#[test]
fn plan_lists_files_and_dry_run_touches_nothing() {
    let tree = TempTree::new("dry");
    tree.file("a.tmp", 100);
    tree.file("sub/b.tmp", 200);

    let mut index = Index::open_in_memory().unwrap();
    let scan_id = scan_into(&mut index, &tree.root);

    let items = plan(&index, scan_id, &tree.root, 0, 100).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items.iter().map(|item| item.bytes).sum::<u64>(), 300);

    let report = apply(&tree.root, &items, true, |_| panic!("dry run must not delete"));
    assert!(report.dry_run);
    assert_eq!(report.deleted_files, 2);
    assert_eq!(report.deleted_bytes, 300);
    assert!(tree.root.join("a.tmp").exists(), "dry run must keep files");
}

#[test]
fn apply_moves_each_file_and_reports_totals() {
    let tree = TempTree::new("apply");
    tree.file("a.tmp", 10);
    tree.file("sub/b.tmp", 20);
    tree.file("keep.txt", 5);

    let mut index = Index::open_in_memory().unwrap();
    let scan_id = scan_into(&mut index, &tree.root);

    let items = plan(&index, scan_id, &tree.root.join("sub"), 0, 100).unwrap();
    assert_eq!(items.len(), 1);

    let trash = tree.trash.clone();
    let mut counter = 0usize;
    let report = apply(&tree.root, &items, false, move |path| {
        counter += 1;
        let target = trash.join(format!("{counter}-{}", path.file_name().unwrap().to_string_lossy()));
        std::fs::rename(path, target).map_err(|error| error.to_string())
    });

    assert_eq!(report.deleted_files, 1);
    assert_eq!(report.deleted_bytes, 20);
    assert!(report.skipped.is_empty());
    assert!(!tree.root.join("sub/b.tmp").exists());
    assert!(tree.root.join("keep.txt").exists(), "files outside the plan stay");
}

#[test]
fn guard_skips_items_outside_the_rule_root() {
    let tree = TempTree::new("guard");
    tree.file("inside.tmp", 10);
    let outside = std::env::temp_dir().join("mydisk-clean-outside.txt");
    fs::write(&outside, b"nope").unwrap();

    let items = vec![
        CleanItem {
            path: tree.root.join("inside.tmp"),
            bytes: 10,
        },
        CleanItem {
            path: outside.clone(),
            bytes: 4,
        },
    ];

    let report = apply(&tree.root, &items, false, |path| {
        fs::remove_file(path).map_err(|error| error.to_string())
    });

    assert_eq!(report.deleted_files, 1);
    assert_eq!(report.skipped.len(), 1);
    assert!(report.skipped[0].reason.contains("escapes"));
    assert!(outside.exists(), "outside path must not be deleted");

    let _ = fs::remove_file(outside);
}

#[test]
fn audit_rows_are_appended() {
    let tree = TempTree::new("audit");
    tree.file("a.tmp", 1);
    let mut index = Index::open_in_memory().unwrap();
    let scan_id = scan_into(&mut index, &tree.root);

    assert_eq!(index.audit_count().unwrap(), 0);
    index
        .write_audit("clean.apply", "root", 123, false, "ok", "1 file")
        .unwrap();
    assert_eq!(index.audit_count().unwrap(), 1);
    assert!(scan_id > 0);
}

#[test]
fn aggregate_prefix_only_counts_files_under_the_prefix() {
    let tree = TempTree::new("aggregate");
    tree.file("cache/a.bin", 100);
    tree.file("cache/deep/b.bin", 50);
    tree.file("other/c.bin", 900);

    let mut index = Index::open_in_memory().unwrap();
    let scan_id = scan_into(&mut index, &tree.root);

    let (bytes, files) = index
        .aggregate_prefix(scan_id, &tree.root.join("cache"), 0)
        .unwrap();
    assert_eq!(files, 2);
    assert_eq!(bytes, 150);

    let entries: Vec<ScannedEntry> = index
        .files_under(scan_id, &tree.root.join("cache"), 0, 10)
        .unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].size, 100, "largest first");
}
