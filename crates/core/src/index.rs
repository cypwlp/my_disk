//! SQLite index. One row per scanned entry, one row per scan run; the schema is
//! intentionally flat (`parent` is a path, not a foreign key) so a partial scan
//! can be written incrementally and still queried.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

use crate::diff::{DiffReport, TopN};
use crate::models::{EntryKind, ScanStats, ScanStatus, ScanSummary, ScannedEntry};

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Index entries sharing one size; the duplicate finder's first pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeBucket {
    pub size: u64,
    pub files: Vec<ScannedEntry>,
}

pub struct Index {
    conn: Connection,
    in_bulk: bool,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self, IndexError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self, IndexError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, IndexError> {
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA temp_store = MEMORY;

            CREATE TABLE IF NOT EXISTS scan (
                id          INTEGER PRIMARY KEY,
                root        TEXT    NOT NULL,
                started_at  INTEGER NOT NULL,
                finished_at INTEGER,
                status      TEXT    NOT NULL,
                files       INTEGER NOT NULL DEFAULT 0,
                dirs        INTEGER NOT NULL DEFAULT 0,
                bytes       INTEGER NOT NULL DEFAULT 0,
                skipped     INTEGER NOT NULL DEFAULT 0,
                options     TEXT
            );

            CREATE TABLE IF NOT EXISTS entry (
                scan_id INTEGER NOT NULL REFERENCES scan(id) ON DELETE CASCADE,
                path    TEXT    NOT NULL,
                parent  TEXT    NOT NULL,
                name    TEXT    NOT NULL,
                kind    TEXT    NOT NULL,
                size    INTEGER NOT NULL,
                mtime   INTEGER
            );

            -- Full-file hashes keyed by content identity (path + size + mtime),
            -- so a repeat duplicate scan only hashes what actually changed.
            CREATE TABLE IF NOT EXISTS hash_cache (
                path      TEXT    PRIMARY KEY,
                size      INTEGER NOT NULL,
                mtime     INTEGER,
                hash      TEXT    NOT NULL,
                hashed_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS audit (
                id      INTEGER PRIMARY KEY,
                ts      INTEGER NOT NULL,
                action  TEXT    NOT NULL,
                target  TEXT    NOT NULL,
                bytes   INTEGER,
                dry_run INTEGER NOT NULL,
                result  TEXT    NOT NULL,
                detail  TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_entry_parent ON entry(scan_id, parent);
            CREATE INDEX IF NOT EXISTS idx_entry_size   ON entry(scan_id, size DESC);
            CREATE INDEX IF NOT EXISTS idx_entry_kind   ON entry(scan_id, kind);
            "#,
        )?;
        Ok(Self { conn, in_bulk: false })
    }

    /// Opens one transaction for the whole scan. Without this each batch costs
    /// its own WAL commit, which dominates the run time on large trees.
    /// `synchronous = OFF` trades crash durability for speed: the index is
    /// derived data and can always be rebuilt by scanning again.
    pub fn begin_bulk(&mut self) -> Result<(), IndexError> {
        if self.in_bulk {
            return Ok(());
        }
        self.conn.execute_batch("PRAGMA synchronous = OFF;")?;
        self.conn.execute_batch("BEGIN IMMEDIATE;")?;
        self.in_bulk = true;
        Ok(())
    }

    pub fn end_bulk(&mut self) -> Result<(), IndexError> {
        if !self.in_bulk {
            return Ok(());
        }
        self.conn.execute_batch("COMMIT; PRAGMA synchronous = NORMAL;")?;
        self.in_bulk = false;
        Ok(())
    }

    pub fn scans(&self, limit: usize) -> Result<Vec<ScanSummary>, IndexError> {
        let mut statement = self.conn.prepare(
            "SELECT id, root, status, files, dirs, bytes, skipped, started_at, finished_at
               FROM scan ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit as i64], map_summary)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn begin_scan(&mut self, root: &Path, options_json: &str) -> Result<i64, IndexError> {
        self.conn.execute(
            "INSERT INTO scan (root, started_at, status, options) VALUES (?1, ?2, ?3, ?4)",
            params![
                root.to_string_lossy(),
                now_secs(),
                ScanStatus::Running.as_str(),
                options_json
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Writes a batch of file/symlink rows in a single transaction.
    pub fn write_entries(&mut self, scan_id: i64, entries: &[ScannedEntry]) -> Result<(), IndexError> {
        if entries.is_empty() {
            return Ok(());
        }

        if self.in_bulk {
            insert_rows(&self.conn, scan_id, entries)?;
            return Ok(());
        }

        let tx = self.conn.transaction()?;
        insert_rows(&tx, scan_id, entries)?;
        tx.commit()?;
        Ok(())
    }

    pub fn finish_scan(
        &mut self,
        scan_id: i64,
        status: ScanStatus,
        stats: &ScanStats,
    ) -> Result<(), IndexError> {
        self.conn.execute(
            "UPDATE scan
                SET finished_at = ?1, status = ?2, files = ?3, dirs = ?4, bytes = ?5, skipped = ?6
              WHERE id = ?7",
            params![
                now_secs(),
                status.as_str(),
                stats.files as i64,
                stats.dirs as i64,
                stats.bytes as i64,
                stats.skipped.len() as i64,
                scan_id,
            ],
        )?;
        Ok(())
    }

    pub fn summary(&self, scan_id: i64) -> Result<Option<ScanSummary>, IndexError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, root, status, files, dirs, bytes, skipped, started_at, finished_at
                   FROM scan WHERE id = ?1",
                params![scan_id],
                map_summary,
            )
            .optional()?;
        Ok(row)
    }

    pub fn latest_scan_id(&self) -> Result<Option<i64>, IndexError> {
        Ok(self
            .conn
            .query_row("SELECT id FROM scan ORDER BY id DESC LIMIT 1", [], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?)
    }

    pub fn latest_scan_for_root(&self, root: &Path) -> Result<Option<ScanSummary>, IndexError> {
        let root = root.to_string_lossy().into_owned();
        Ok(self
            .conn
            .query_row(
                "SELECT id, root, status, files, dirs, bytes, skipped, started_at, finished_at
                   FROM scan WHERE root = ?1 ORDER BY id DESC LIMIT 1",
                params![root],
                map_summary,
            )
            .optional()?)
    }

    pub fn previous_scan_id(&self, before: i64) -> Result<Option<i64>, IndexError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM scan WHERE id < ?1 ORDER BY id DESC LIMIT 1",
                params![before],
                |row| row.get::<_, i64>(0),
            )
            .optional()?)
    }

    /// Compares two scans file-by-file in path order (a merge join over two
    /// cursors), keeping only the `top` largest changes per category so memory
    /// stays flat for very large trees.
    pub fn diff(&self, from_scan: i64, to_scan: i64, top: usize) -> Result<DiffReport, IndexError> {
        let mut left_statement = self.conn.prepare(
            "SELECT path, size FROM entry WHERE scan_id = ?1 AND kind = 'file' ORDER BY path",
        )?;
        let mut right_statement = self.conn.prepare(
            "SELECT path, size FROM entry WHERE scan_id = ?1 AND kind = 'file' ORDER BY path",
        )?;

        let mut left_rows = left_statement.query(params![from_scan])?;
        let mut right_rows = right_statement.query(params![to_scan])?;

        let mut report = DiffReport {
            from_scan,
            to_scan,
            ..DiffReport::default()
        };
        let mut added = TopN::new(top);
        let mut removed = TopN::new(top);
        let mut grew = TopN::new(top);
        let mut shrank = TopN::new(top);

        let mut left = next_row(&mut left_rows)?;
        let mut right = next_row(&mut right_rows)?;

        loop {
            match (left.take(), right.take()) {
                (None, None) => break,
                (Some((left_path, left_size)), Some((right_path, right_size))) => {
                    if left_path < right_path {
                        // Present in the old scan only.
                        report.files_removed += 1;
                        report.removed_bytes += left_size;
                        removed.push(left_size, left_path, left_size, 0);
                        left = next_row(&mut left_rows)?;
                        right = Some((right_path, right_size));
                    } else if left_path > right_path {
                        // Present in the new scan only.
                        report.files_added += 1;
                        report.added_bytes += right_size;
                        added.push(right_size, right_path, 0, right_size);
                        right = next_row(&mut right_rows)?;
                        left = Some((left_path, left_size));
                    } else {
                        if right_size > left_size {
                            let delta = right_size - left_size;
                            report.files_grew += 1;
                            report.grew_bytes += delta;
                            grew.push(delta, left_path, left_size, right_size);
                        } else if right_size < left_size {
                            let delta = left_size - right_size;
                            report.files_shrank += 1;
                            report.shrank_bytes += delta;
                            shrank.push(delta, left_path, left_size, right_size);
                        }
                        left = next_row(&mut left_rows)?;
                        right = next_row(&mut right_rows)?;
                    }
                }
                (Some((left_path, left_size)), None) => {
                    report.files_removed += 1;
                    report.removed_bytes += left_size;
                    removed.push(left_size, left_path, left_size, 0);
                    left = next_row(&mut left_rows)?;
                }
                (None, Some((right_path, right_size))) => {
                    report.files_added += 1;
                    report.added_bytes += right_size;
                    added.push(right_size, right_path, 0, right_size);
                    right = next_row(&mut right_rows)?;
                }
            }
        }

        report.net_delta = report.added_bytes as i64 + report.grew_bytes as i64
            - report.removed_bytes as i64
            - report.shrank_bytes as i64;
        report.top_added = added.into_sorted();
        report.top_removed = removed.into_sorted();
        report.top_grew = grew.into_sorted();
        report.top_shrank = shrank.into_sorted();
        Ok(report)
    }

    /// Files whose size appears more than once, grouped by size. Sizes are
    /// ordered by duplicated bytes so the biggest wins show up first.
    /// Reuses a previous full-file hash when size and mtime are unchanged.
    pub fn cached_hash(
        &self,
        path: &Path,
        size: u64,
        mtime: Option<i64>,
    ) -> Result<Option<String>, IndexError> {
        let key = path.to_string_lossy().into_owned();
        let found = self
            .conn
            .query_row(
                "SELECT hash FROM hash_cache WHERE path = ?1 AND size = ?2 AND mtime IS ?3",
                params![key, size as i64, mtime],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(found)
    }

    pub fn record_hash(
        &self,
        path: &Path,
        size: u64,
        mtime: Option<i64>,
        hash: &str,
    ) -> Result<(), IndexError> {
        let key = path.to_string_lossy().into_owned();
        self.conn.execute(
            "INSERT INTO hash_cache (path, size, mtime, hash, hashed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(path) DO UPDATE SET
                 size = excluded.size, mtime = excluded.mtime,
                 hash = excluded.hash, hashed_at = excluded.hashed_at",
            params![key, size as i64, mtime, hash, now_secs()],
        )?;
        Ok(())
    }

    pub fn duplicate_candidates(
        &self,
        scan_id: i64,
        min_size: u64,
        exclude: &[String],
    ) -> Result<Vec<SizeBucket>, IndexError> {
        // Paths are stored with the platform separator; normalise before matching
        // so the same exclusion list works on Windows and Unix.
        let exclusions: String = exclude
            .iter()
            .map(|name| {
                // Escape LIKE metacharacters: "!" is the ESCAPE char, so "_" must
                // become "!_" and not disappear (that would turn node_modules into
                // nodemodules and silently match nothing).
                let cleaned = name
                    .replace("\\", "")
                    .replace('!', "!!")
                    .replace('%', "!%")
                    .replace('_', "!_");
                format!(" AND {PATH_NORMALIZED} NOT LIKE '%/{cleaned}/%' ESCAPE '!'")
            })
            .collect();

        let sql = format!(
            "SELECT size, path, parent, name, kind, mtime
               FROM entry
              WHERE scan_id = ?1 AND kind = 'file' AND size >= ?2{exclusions}
                AND size IN (
                    SELECT size FROM entry
                     WHERE scan_id = ?1 AND kind = 'file' AND size >= ?2{exclusions}
                     GROUP BY size HAVING COUNT(*) > 1
                )
              ORDER BY size DESC, path ASC"
        );
        let mut statement = self.conn.prepare(&sql)?;

        let rows = statement.query_map(params![scan_id, min_size as i64], |row| {
            let size: i64 = row.get(0)?;
            Ok((
                size,
                ScannedEntry {
                    path: PathBuf::from(row.get::<_, String>(1)?),
                    parent: PathBuf::from(row.get::<_, String>(2)?),
                    name: row.get(3)?,
                    kind: EntryKind::File,
                    size: size as u64,
                    mtime: row.get(5)?,
                },
            ))
        })?;

        let mut buckets: Vec<SizeBucket> = Vec::new();
        for row in rows {
            let (size, entry) = row?;
            match buckets.last_mut() {
                Some(bucket) if bucket.size == size as u64 => bucket.files.push(entry),
                _ => buckets.push(SizeBucket {
                    size: size as u64,
                    files: vec![entry],
                }),
            }
        }

        Ok(buckets)
    }

    pub fn top_files(&self, scan_id: i64, limit: usize) -> Result<Vec<ScannedEntry>, IndexError> {
        self.select_entries(
            "SELECT path, parent, name, kind, size, mtime
               FROM entry WHERE scan_id = ?1 AND kind = 'file'
              ORDER BY size DESC, path ASC LIMIT ?2",
            scan_id,
            limit,
        )
    }

    pub fn largest_dirs(&self, scan_id: i64, limit: usize) -> Result<Vec<ScannedEntry>, IndexError> {
        self.select_entries(
            "SELECT path, parent, name, kind, size, mtime
               FROM entry WHERE scan_id = ?1 AND kind = 'dir'
              ORDER BY size DESC, path ASC LIMIT ?2",
            scan_id,
            limit,
        )
    }

    pub fn aggregate_prefix(
        &self,
        scan_id: i64,
        prefix: &Path,
        min_age_days: u32,
    ) -> Result<(u64, u64), IndexError> {
        let cutoff = now_secs() - i64::from(min_age_days) * 86_400;
        let sql = format!(
            "SELECT COALESCE(SUM(size), 0), COUNT(*) FROM entry
              WHERE scan_id = ?1 AND kind = 'file'
                AND {PATH_NORMALIZED} LIKE ?2 ESCAPE '!'
                AND (mtime IS NULL OR mtime <= ?3)"
        );
        self.conn
            .query_row(&sql, params![scan_id, prefix_pattern(prefix), cutoff], |row| {
                Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64))
            })
            .map_err(IndexError::from)
    }

    pub fn files_under(
        &self,
        scan_id: i64,
        prefix: &Path,
        min_age_days: u32,
        limit: usize,
    ) -> Result<Vec<ScannedEntry>, IndexError> {
        let cutoff = now_secs() - i64::from(min_age_days) * 86_400;
        let sql = format!(
            "SELECT path, parent, name, kind, size, mtime FROM entry
              WHERE scan_id = ?1 AND kind = 'file'
                AND {PATH_NORMALIZED} LIKE ?2 ESCAPE '!'
                AND (mtime IS NULL OR mtime <= ?3)
              ORDER BY size DESC, path ASC LIMIT ?4"
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map(
            params![scan_id, prefix_pattern(prefix), cutoff, limit as i64],
            map_entry,
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn write_audit(
        &mut self,
        action: &str,
        target: &str,
        bytes: u64,
        dry_run: bool,
        result: &str,
        detail: &str,
    ) -> Result<(), IndexError> {
        self.conn.execute(
            "INSERT INTO audit (ts, action, target, bytes, dry_run, result, detail)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                now_secs(),
                action,
                target,
                bytes as i64,
                if dry_run { 1 } else { 0 },
                result,
                detail
            ],
        )?;
        Ok(())
    }

    pub fn audit_count(&self) -> Result<u64, IndexError> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM audit", [], |row| {
            row.get::<_, i64>(0)
        })? as u64)
    }

    pub fn children(&self, scan_id: i64, parent: &Path) -> Result<Vec<ScannedEntry>, IndexError> {
        let mut stmt = self.conn.prepare(
            // The scan root is stored with itself as parent; exclude it so the
            // UI does not list the whole tree as its own child.
            "SELECT path, parent, name, kind, size, mtime
               FROM entry WHERE scan_id = ?1 AND parent = ?2 AND path <> ?2
              ORDER BY size DESC, name ASC",
        )?;
        let rows = stmt.query_map(params![scan_id, parent.to_string_lossy()], map_entry)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    fn select_entries(
        &self,
        sql: &str,
        scan_id: i64,
        limit: usize,
    ) -> Result<Vec<ScannedEntry>, IndexError> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map(params![scan_id, limit as i64], map_entry)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

fn map_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<ScannedEntry> {
    Ok(ScannedEntry {
        path: PathBuf::from(row.get::<_, String>(0)?),
        parent: PathBuf::from(row.get::<_, String>(1)?),
        name: row.get(2)?,
        kind: EntryKind::from_str(&row.get::<_, String>(3)?),
        size: row.get::<_, i64>(4)? as u64,
        mtime: row.get(5)?,
    })
}

const PATH_NORMALIZED: &str = r"replace(path, '\', '/')";

fn prefix_pattern(prefix: &Path) -> String {
    // Scans may have been started with `C:/x` while a rule expands to `C:\x`,
    // so both sides are normalised to forward slashes before comparing.
    let mut value = prefix.to_string_lossy().replace('\\', "/");
    if !value.ends_with('/') {
        value.push('/');
    }
    format!("{}%", crate::rules::escape_like(&value))
}

/// Rows per statement. 400 rows x 7 columns stays well under SQLite's default
/// 32,766-variable limit while cutting the number of statements by 400x.
const INSERT_BATCH_ROWS: usize = 400;
const INSERT_COLUMNS: usize = 7;

fn insert_rows(
    conn: &Connection,
    scan_id: i64,
    entries: &[ScannedEntry],
) -> rusqlite::Result<()> {
    for chunk in entries.chunks(INSERT_BATCH_ROWS) {
        let mut sql = String::with_capacity(64 + chunk.len() * 24);
        sql.push_str(
            "INSERT INTO entry (scan_id, path, parent, name, kind, size, mtime) VALUES ",
        );
        for row in 0..chunk.len() {
            if row > 0 {
                sql.push(',');
            }
            sql.push('(');
            for column in 0..INSERT_COLUMNS {
                if column > 0 {
                    sql.push(',');
                }
                sql.push('?');
                sql.push_str(&(row * INSERT_COLUMNS + column + 1).to_string());
            }
            sql.push(')');
        }

        let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() * INSERT_COLUMNS);
        for entry in chunk {
            values.push(rusqlite::types::Value::Integer(scan_id));
            values.push(rusqlite::types::Value::Text(
                entry.path.to_string_lossy().into_owned(),
            ));
            values.push(rusqlite::types::Value::Text(
                entry.parent.to_string_lossy().into_owned(),
            ));
            values.push(rusqlite::types::Value::Text(entry.name.clone()));
            values.push(rusqlite::types::Value::Text(entry.kind.as_str().to_string()));
            values.push(rusqlite::types::Value::Integer(entry.size as i64));
            values.push(match entry.mtime {
                Some(mtime) => rusqlite::types::Value::Integer(mtime),
                None => rusqlite::types::Value::Null,
            });
        }

        let mut statement = conn.prepare_cached(&sql)?;
        statement.execute(rusqlite::params_from_iter(values.iter()))?;
    }

    Ok(())
}

fn map_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<ScanSummary> {
    Ok(ScanSummary {
        id: row.get(0)?,
        root: PathBuf::from(row.get::<_, String>(1)?),
        status: row.get(2)?,
        files: row.get::<_, i64>(3)? as u64,
        dirs: row.get::<_, i64>(4)? as u64,
        bytes: row.get::<_, i64>(5)? as u64,
        skipped: row.get::<_, i64>(6)? as u64,
        started_at: row.get(7)?,
        finished_at: row.get(8)?,
    })
}

fn next_row(rows: &mut rusqlite::Rows<'_>) -> rusqlite::Result<Option<(String, u64)>> {
    match rows.next()? {
        Some(row) => Ok(Some((row.get(0)?, row.get::<_, i64>(1)? as u64))),
        None => Ok(None),
    }
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or(0)
}
