//! Snapshot-to-snapshot comparison: "what grew since last time".
//!
//! This is the feature that makes the index worth keeping. Rows are merged in
//! path order with two cursors, so memory stays flat even for a million files.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryChange {
    pub path: String,
    pub before: u64,
    pub after: u64,
    pub delta: i64,
}

impl EntryChange {
    fn new(path: String, before: u64, after: u64) -> Self {
        Self {
            path,
            before,
            after,
            delta: after as i64 - before as i64,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffReport {
    pub from_scan: i64,
    pub to_scan: i64,
    pub files_added: u64,
    pub files_removed: u64,
    pub files_grew: u64,
    pub files_shrank: u64,
    pub added_bytes: u64,
    pub removed_bytes: u64,
    pub grew_bytes: u64,
    pub shrank_bytes: u64,
    pub net_delta: i64,
    pub top_added: Vec<EntryChange>,
    pub top_removed: Vec<EntryChange>,
    pub top_grew: Vec<EntryChange>,
    pub top_shrank: Vec<EntryChange>,
}

impl DiffReport {
    pub fn net_description(&self) -> String {
        let sign = if self.net_delta >= 0 { "+" } else { "" };
        format!("{sign}{} bytes", self.net_delta)
    }
}

/// Keeps the N largest absolute changes without holding every change in memory.
pub(crate) struct TopN {
    limit: usize,
    heap: BinaryHeap<Reverse<(u64, String, u64, u64)>>,
}

impl TopN {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            heap: BinaryHeap::new(),
        }
    }

    pub(crate) fn push(&mut self, magnitude: u64, path: String, before: u64, after: u64) {
        if self.limit == 0 {
            return;
        }
        self.heap.push(Reverse((magnitude, path, before, after)));
        if self.heap.len() > self.limit {
            self.heap.pop();
        }
    }

    pub(crate) fn into_sorted(self) -> Vec<EntryChange> {
        let mut changes: Vec<EntryChange> = self
            .heap
            .into_iter()
            .map(|Reverse((_, path, before, after))| EntryChange::new(path, before, after))
            .collect();
        changes.sort_by(|left, right| {
            right
                .delta
                .unsigned_abs()
                .cmp(&left.delta.unsigned_abs())
                .then_with(|| left.path.cmp(&right.path))
        });
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_n_keeps_only_the_largest_changes() {
        let mut top = TopN::new(2);
        top.push(10, "small".into(), 0, 10);
        top.push(500, "big".into(), 0, 500);
        top.push(100, "medium".into(), 0, 100);

        let kept = top.into_sorted();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].path, "big");
        assert_eq!(kept[1].path, "medium");
    }

    #[test]
    fn top_n_orders_shrinks_by_magnitude() {
        let mut top = TopN::new(3);
        top.push(50, "a".into(), 100, 50);
        top.push(900, "b".into(), 1000, 100);

        let kept = top.into_sorted();
        assert_eq!(kept[0].path, "b");
        assert_eq!(kept[0].delta, -900);
        assert_eq!(kept[0].before, 1000);
        assert_eq!(kept[0].after, 100);
    }
}
