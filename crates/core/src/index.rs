//! SQLite index. One row per scanned entry, one row per scan run; the schema is
//! intentionally flat (`parent` is a path, not a foreign key) so a partial scan
//! can be written incrementally and still queried.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

use crate::models::{EntryKind, ScanStats, ScanStatus, ScanSummary, ScannedEntry};

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub struct Index {
    conn: Connection,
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

            CREATE INDEX IF NOT EXISTS idx_entry_parent ON entry(scan_id, parent);
            CREATE INDEX IF NOT EXISTS idx_entry_size   ON entry(scan_id, size DESC);
            CREATE INDEX IF NOT EXISTS idx_entry_kind   ON entry(scan_id, kind);
            "#,
        )?;
        Ok(Self { conn })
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
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO entry (scan_id, path, parent, name, kind, size, mtime)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for entry in entries {
                stmt.execute(params![
                    scan_id,
                    entry.path.to_string_lossy(),
                    entry.parent.to_string_lossy(),
                    entry.name,
                    entry.kind.as_str(),
                    entry.size as i64,
                    entry.mtime,
                ])?;
            }
        }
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
                |row| {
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
                },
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

    pub fn children(&self, scan_id: i64, parent: &Path) -> Result<Vec<ScannedEntry>, IndexError> {
        let mut stmt = self.conn.prepare(
            "SELECT path, parent, name, kind, size, mtime
               FROM entry WHERE scan_id = ?1 AND parent = ?2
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

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or(0)
}
