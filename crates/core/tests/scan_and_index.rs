use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mydisk_core::{guard, scan, Cancel, Index, ScanOptions, ScanStatus};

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
        root.push(format!("mydisk-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn file(&self, relative: &str, bytes: usize) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, vec![b'x'; bytes]).unwrap();
        path
    }

    fn dir(&self, relative: &str) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(&path).unwrap();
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

#[test]
fn scan_reports_files_bytes_and_directory_sizes() {
    let tree = TempTree::new("sizes");
    tree.file("a.txt", 10);
    tree.file("sub/b.txt", 20);
    tree.file("sub/deep/c.txt", 30);

    let outcome = scan(
        &ScanOptions::new(tree.path()),
        &Cancel::new(),
        |_| {},
        |_| {},
    )
    .unwrap();

    assert_eq!(outcome.stats.files, 3);
    assert_eq!(outcome.stats.bytes, 60);
    assert_eq!(outcome.stats.dirs, 3, "root + sub + deep");
    assert!(!outcome.stats.cancelled);

    let size_of = |target: &Path| {
        outcome
            .dirs
            .iter()
            .find(|entry| entry.path == target)
            .unwrap_or_else(|| panic!("missing dir row for {}", target.display()))
            .size
    };
    assert_eq!(size_of(tree.path()), 60);
    assert_eq!(size_of(&tree.path().join("sub")), 50);
    assert_eq!(size_of(&tree.path().join("sub/deep")), 30);
}

#[test]
fn cancel_mid_scan_keeps_partial_results() {
    let tree = TempTree::new("cancel");
    for index in 0..200 {
        tree.file(&format!("d{}/f{index}.bin", index % 10), 4);
    }

    let cancel = Cancel::new();
    let mut batches = 0usize;
    let outcome = scan(
        &ScanOptions::new(tree.path()).with_batch_size(5),
        &cancel,
        |batch| {
            batches += 1;
            if batches == 1 {
                assert!(!batch.is_empty());
                cancel.cancel();
            }
        },
        |_| {},
    )
    .unwrap();

    assert!(outcome.stats.cancelled, "cancellation must be observable");
    assert!(
        outcome.stats.files < 200,
        "cancel must stop early, saw {} files",
        outcome.stats.files
    );
}

#[test]
fn index_roundtrip_answers_the_questions_the_ui_needs() {
    let tree = TempTree::new("index");
    tree.file("a.bin", 100);
    tree.file("sub/b.bin", 300);
    tree.dir("empty");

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

    let summary = index.summary(scan_id).unwrap().expect("summary row");
    assert_eq!(summary.files, 2);
    assert_eq!(summary.bytes, 400);
    assert_eq!(summary.status, "done");

    let top = index.top_files(scan_id, 10).unwrap();
    assert_eq!(top.len(), 2);
    assert_eq!(top[0].size, 300);
    assert!(top[0].path.ends_with("b.bin"));

    let dirs = index.largest_dirs(scan_id, 10).unwrap();
    assert_eq!(dirs[0].path, tree.path(), "root must be the largest dir");
    assert_eq!(dirs[0].size, 400);

    let children = index.children(scan_id, tree.path()).unwrap();
    let names: Vec<&str> = children.iter().map(|entry| entry.name.as_str()).collect();
    assert!(names.contains(&"sub"));
    assert!(names.contains(&"a.bin"));
    assert!(names.contains(&"empty"));
    assert!(
        !children.iter().any(|entry| entry.path == tree.path()),
        "the scan root must not be listed as its own child"
    );
}

#[test]
fn guard_rejects_protected_paths_and_escapes() {
    assert_eq!(guard::normalize(Path::new("./a/../b")), PathBuf::from("b"));
    assert!(guard::has_parent_escape(Path::new("../../etc/passwd")));
    assert!(!guard::has_parent_escape(Path::new("a/b/../c")));

    #[cfg(windows)]
    {
        assert!(guard::forbidden_reason(Path::new(r"C:\Windows\System32\drivers")).is_some());
        assert!(guard::forbidden_reason(Path::new(r"c:\windows")).is_some());
        assert!(guard::forbidden_reason(Path::new(r"C:\Windows.old")).is_none());
        assert!(guard::forbidden_reason(Path::new(r"C:\Users\me\Downloads")).is_none());
    }

    #[cfg(unix)]
    {
        assert!(guard::forbidden_reason(Path::new("/etc/passwd")).is_some());
        assert!(guard::forbidden_reason(Path::new("/usr/lib")).is_some());
        assert!(guard::forbidden_reason(Path::new("/home/me/files")).is_none());
    }
}

#[test]
fn ensure_within_rejects_traversal() {
    let tree = TempTree::new("within");
    let inside = tree.file("ok.txt", 1);

    assert!(guard::ensure_within(tree.path(), &inside).is_ok());

    let outside = std::env::temp_dir().join("mydisk-definitely-outside.txt");
    assert!(guard::ensure_within(tree.path(), &outside).is_err());
}

#[cfg(unix)]
#[test]
fn symlinks_are_recorded_but_not_followed() {
    use std::os::unix::fs::symlink;

    let tree = TempTree::new("symlink");
    tree.file("a/file.bin", 8);
    symlink(tree.path(), tree.path().join("a/loop")).unwrap();

    let outcome = scan(
        &ScanOptions::new(tree.path()),
        &Cancel::new(),
        |_| {},
        |_| {},
    )
    .unwrap();

    assert_eq!(outcome.stats.files, 1, "must not walk through the link");
    assert_eq!(outcome.stats.symlinks, 1);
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
fn diff_reports_added_grew_and_removed_files() {
    let tree = TempTree::new("diff");
    tree.file("a.bin", 100);
    tree.file("b.bin", 200);

    let mut index = Index::open_in_memory().unwrap();
    let first = scan_into(&mut index, tree.path());

    tree.file("a.bin", 300);
    fs::remove_file(tree.path().join("b.bin")).unwrap();
    tree.file("c.bin", 50);

    let second = scan_into(&mut index, tree.path());
    let report = index.diff(first, second, 10).unwrap();

    assert_eq!(report.added_bytes, 50);
    assert_eq!(report.removed_bytes, 200);
    assert_eq!(report.grew_bytes, 200);
    assert_eq!(report.shrank_bytes, 0);
    assert_eq!(report.net_delta, 50);

    assert_eq!(report.top_grew.len(), 1);
    assert!(report.top_grew[0].path.ends_with("a.bin"));
    assert_eq!(report.top_grew[0].delta, 200);
    assert!(report
        .top_added
        .iter()
        .any(|change| change.path.ends_with("c.bin")));
    assert!(report
        .top_removed
        .iter()
        .any(|change| change.path.ends_with("b.bin")));
}

#[test]
fn previous_scan_id_walks_backwards() {
    let tree = TempTree::new("previous");
    tree.file("a.bin", 10);

    let mut index = Index::open_in_memory().unwrap();
    let first = scan_into(&mut index, tree.path());
    let second = scan_into(&mut index, tree.path());

    assert_eq!(index.latest_scan_id().unwrap(), Some(second));
    assert_eq!(index.previous_scan_id(second).unwrap(), Some(first));
    assert_eq!(index.previous_scan_id(first).unwrap(), None);
}
