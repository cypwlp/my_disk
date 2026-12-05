use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mydisk_core::dupes::{find_duplicates, hash_full, DuplicateOptions, DEFAULT_MIN_SIZE};
use mydisk_core::{scan, Cancel, Index, ScanOptions, ScanStatus};

struct TempTree {
    root: PathBuf,
}

impl TempTree {
    fn new(tag: &str) -> Self {
        let mut root = std::env::temp_dir();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        root.push(format!("mydisk-dupes-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn bytes(&self, relative: &str, content: &[u8]) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, content).unwrap();
        path
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn index_tree(tree: &TempTree) -> (Index, i64) {
    let mut index = Index::open_in_memory().unwrap();
    let scan_id = index.begin_scan(tree.path(), "{}").unwrap();
    let outcome = scan(
        &ScanOptions::new(tree.path()),
        &Cancel::new(),
        |batch| index.write_entries(scan_id, batch).unwrap(),
        |_| {},
    )
    .unwrap();
    index.write_entries(scan_id, &outcome.dirs).unwrap();
    index
        .finish_scan(scan_id, ScanStatus::Done, &outcome.stats)
        .unwrap();
    (index, scan_id)
}

fn payload(size: usize, fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; size];
    // Make the tail differ between fills so a prefix-only comparison is not enough.
    if let Some(last) = bytes.last_mut() {
        *last = fill.wrapping_add(1);
    }
    bytes
}

#[test]
fn identical_files_are_grouped_and_size_only_matches_are_not() {
    let tree = TempTree::new("basic");
    let content = payload(5000, b'a');
    tree.bytes("keep/one.bin", &content);
    tree.bytes("copy/two.bin", &content);
    // Same size, different bytes: must not be grouped.
    tree.bytes("other/three.bin", &payload(5000, b'z'));

    let (index, scan_id) = index_tree(&tree);
    let report = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();

    assert_eq!(report.groups.len(), 1, "only the real pair should group");
    let group = &report.groups[0];
    assert_eq!(group.size, 5000);
    assert_eq!(group.files.len(), 2);
    assert_eq!(group.wasted_bytes, 5000);
    assert_eq!(report.wasted_bytes, 5000);
    assert!(!report.truncated);

    let paths: Vec<&str> = group.files.iter().map(|file| file.path.as_str()).collect();
    assert!(paths.iter().any(|path| path.contains("one.bin")));
    assert!(paths.iter().any(|path| path.contains("two.bin")));
}

#[test]
fn min_size_filters_small_duplicates() {
    let tree = TempTree::new("minsize");
    let tiny = payload(10, b't');
    tree.bytes("a.bin", &tiny);
    tree.bytes("b.bin", &tiny);

    let (index, scan_id) = index_tree(&tree);

    let with_default = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();
    assert!(with_default.groups.is_empty());
    assert_eq!(with_default.candidate_files, 0);

    let everything = find_duplicates(
        &index,
        scan_id,
        &DuplicateOptions {
            min_size: 1,
            ..DuplicateOptions::default()
        },
    )
    .unwrap();
    assert_eq!(everything.groups.len(), 1);
    assert_eq!(everything.groups[0].size, 10);
}

#[test]
fn three_copies_report_two_wasted_files() {
    let tree = TempTree::new("three");
    let content = payload(2048, b'q');
    tree.bytes("x/one.bin", &content);
    tree.bytes("y/two.bin", &content);
    tree.bytes("z/three.bin", &content);

    let (index, scan_id) = index_tree(&tree);
    let report = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();

    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].files.len(), 3);
    assert_eq!(report.groups[0].wasted_bytes, 4096);
    assert_eq!(report.hashed_full, 3);
}

#[test]
fn groups_are_ordered_by_wasted_bytes() {
    let tree = TempTree::new("order");
    let small = payload(2000, b's');
    let large = payload(9000, b'l');
    tree.bytes("a/s1.bin", &small);
    tree.bytes("b/s2.bin", &small);
    tree.bytes("c/l1.bin", &large);
    tree.bytes("d/l2.bin", &large);

    let (index, scan_id) = index_tree(&tree);
    let report = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();

    assert_eq!(report.groups.len(), 2);
    assert_eq!(report.groups[0].size, 9000);
    assert_eq!(report.wasted_bytes, 11_000);
}

#[test]
fn hashing_a_missing_file_returns_none_instead_of_panicking() {
    assert!(hash_full(Path::new("definitely-not-here-xyz.bin")).is_none());
}

#[test]
fn default_min_size_is_a_kilobyte() {
    assert_eq!(DEFAULT_MIN_SIZE, 1024);
}
