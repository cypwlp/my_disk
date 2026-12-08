use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mydisk_core::dupes::{
    find_duplicates, hash_full, plan_cleanup, DuplicateOptions, KeepStrategy, DEFAULT_EXCLUDES,
    DEFAULT_MIN_SIZE,
};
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

#[test]
fn plan_cleanup_keeps_one_copy_per_group() {
    let tree = TempTree::new("plan");
    let content = payload(4096, b'p');
    let older = tree.bytes("originals/one.bin", &content);
    let middle = tree.bytes("copies/two.bin", &content);
    let newer = tree.bytes("copies/three.bin", &content);

    // Distinct mtimes so Oldest/Newest are unambiguous.
    let now = SystemTime::now();
    for (path, age) in [(&older, 300u64), (&middle, 200), (&newer, 100)] {
        let stamp = now - std::time::Duration::from_secs(age);
        let stamp = stamp.duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(stamp as u64))
            .unwrap();
    }

    let (index, scan_id) = index_tree(&tree);
    let report = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();
    assert_eq!(report.groups.len(), 1);

    let oldest = plan_cleanup(&report, KeepStrategy::Oldest);
    assert_eq!(oldest.keep, vec![older.clone()]);
    assert_eq!(oldest.items.len(), 2);
    assert_eq!(oldest.bytes, 8192);
    assert_eq!(oldest.groups, 1);

    let newest = plan_cleanup(&report, KeepStrategy::Newest);
    assert_eq!(newest.keep, vec![newer.clone()]);

    let shortest = plan_cleanup(&report, KeepStrategy::ShortestPath);
    assert_eq!(shortest.keep.len(), 1);
    assert!(shortest.items.len() == 2);

    // Every loser is exactly one of the other two files.
    let losers: Vec<&std::path::PathBuf> = oldest.items.iter().map(|item| &item.path).collect();
    assert!(losers.contains(&&middle));
    assert!(losers.contains(&&newer));
}

#[test]
fn keep_strategy_parses_the_cli_values() {
    assert_eq!(KeepStrategy::parse("oldest"), Some(KeepStrategy::Oldest));
    assert_eq!(KeepStrategy::parse("NEWEST"), Some(KeepStrategy::Newest));
    assert_eq!(KeepStrategy::parse("shortest"), Some(KeepStrategy::ShortestPath));
    assert_eq!(KeepStrategy::parse("whatever"), None);
}

#[test]
fn cleanup_plan_feeds_the_audited_apply_path() {
    let tree = TempTree::new("apply");
    let content = payload(2048, b'k');
    let keep = tree.bytes("keep/one.bin", &content);
    let drop_a = tree.bytes("xlong/two.bin", &content);
    let drop_b = tree.bytes("ylong/three.bin", &content);

    let (index, scan_id) = index_tree(&tree);
    let report = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();

    // Shortest path wins: "keep/one.bin" is the shortest of the three.
    let plan = plan_cleanup(&report, KeepStrategy::ShortestPath);
    assert_eq!(plan.keep, vec![keep.clone()]);

    let mut touched: Vec<PathBuf> = Vec::new();
    let outcome = mydisk_core::apply(tree.path(), &plan.items, false, |path| {
        touched.push(path.to_path_buf());
        Ok(())
    });

    assert_eq!(outcome.deleted_files, 2);
    assert_eq!(outcome.deleted_bytes, 4096);
    assert!(outcome.skipped.is_empty());

    touched.sort();
    let mut expected = vec![drop_a, drop_b];
    expected.sort();
    assert_eq!(touched, expected, "the kept copy must never be handed to the deleter");
    assert!(keep.exists(), "plan_cleanup must not touch the filesystem");
}

#[test]
fn excluded_directories_are_skipped_by_default() {
    let tree = TempTree::new("exclude");
    let content = payload(4096, b'e');
    tree.bytes("app/index.js", &content);
    tree.bytes("node_modules/pkg/index.js", &content);
    tree.bytes("node_modules/other/index.js", &content);

    let (index, scan_id) = index_tree(&tree);

    let default = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();
    assert!(default.groups.is_empty(), "node_modules must be ignored by default");

    let everywhere = find_duplicates(
        &index,
        scan_id,
        &DuplicateOptions {
            exclude: Vec::new(),
            ..DuplicateOptions::default()
        },
    )
    .unwrap();
    assert_eq!(everywhere.groups.len(), 1);
    assert_eq!(everywhere.groups[0].files.len(), 3);

    let only_app = find_duplicates(
        &index,
        scan_id,
        &DuplicateOptions {
            exclude: vec!["node_modules".to_string(), "app".to_string()],
            ..DuplicateOptions::default()
        },
    )
    .unwrap();
    assert!(only_app.groups.is_empty(), "custom exclusions apply at any depth");
}

#[test]
fn default_exclude_list_covers_the_usual_suspects() {
    for name in ["node_modules", ".git", "target", "__pycache__"] {
        assert!(DEFAULT_EXCLUDES.contains(&name), "{name} should be excluded");
    }
}
#[test]
fn a_second_scan_reuses_cached_hashes() {
    let tree = TempTree::new("cache");
    let content = payload(3000, b'c');
    tree.bytes("a/one.bin", &content);
    tree.bytes("b/two.bin", &content);

    let (index, scan_id) = index_tree(&tree);

    let first = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();
    assert_eq!(first.groups.len(), 1);
    assert_eq!(first.hashed_full, 2);
    assert_eq!(first.hash_hits, 0);

    // Same scan, same files: every full hash comes from the cache.
    let second = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();
    assert_eq!(second.groups.len(), 1);
    assert_eq!(second.hashed_full, 0);
    assert_eq!(second.hash_hits, 2);

    // Touching one copy changes its mtime, so only that one is re-hashed.
    let path = tree.path().join("a/one.bin");
    let stamp = SystemTime::now() - std::time::Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();

    let third = find_duplicates(&index, scan_id, &DuplicateOptions::default()).unwrap();
    assert_eq!(third.groups.len(), 1, "the pair still matches by content");
    assert_eq!(third.hash_hits + third.hashed_full, 2);
}
