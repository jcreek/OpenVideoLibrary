//! A single SQLite owner thread and a bounded admission queue. No SQLite call runs
//! on Tokio's reactor threads; overload is rejected rather than queued forever.
use crate::error::{Error, Result};
use rusqlite::Connection;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio::sync::{mpsc, oneshot};
type Job = Box<dyn FnOnce(&mut Connection) + Send>;
#[derive(Clone)]
pub struct Db {
    tx: mpsc::Sender<Option<Job>>,
    stopping: Arc<AtomicBool>,
    worker: Arc<tokio::sync::Mutex<Option<std::thread::JoinHandle<()>>>>,
}
// Compare registered path components without touching a possibly offline mount.
fn overlapping_library_roots(conn: &Connection) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut stmt = conn.prepare("SELECT id,path FROM libraries ORDER BY id")?;
    let mut rows = stmt.query([])?;
    let mut roots = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        match row.get_ref(1)?.as_str() {
            Ok(path) => roots.push((id, PathBuf::from(path))),
            Err(_) => tracing::warn!(library_id = id, "invalid registered library path"),
        }
    }
    let mut by_path = BTreeMap::new();
    for (id, root) in &roots {
        by_path.entry(root.as_path()).or_insert(*id);
    }
    let mut overlaps = Vec::new();
    for (id, root) in &roots {
        // Include aliases such as a trailing slash, then find the nearest parent.
        if let Some(other) = root
            .ancestors()
            .filter_map(|path| by_path.get(path))
            .find(|other| *other != id)
        {
            overlaps.push((*id, *other));
        }
    }
    Ok(overlaps)
}
impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if !(0..=2).contains(&version) {
            return Err(Error::new(500, "unsupported database schema"));
        }
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000; PRAGMA journal_mode=WAL;",
        )?;
        if version < 2 {
            let tx = conn.transaction()?;
            if version == 0 {
                tx.execute_batch(include_str!("schema.sql"))?;
            }
            tx.execute_batch(include_str!("migrations/002_media_files.sql"))?;
            tx.commit()?;
        }
        // Additive tables leave user_version=2 for legacy backup/restore and rollback.
        // Existing tables and values are never rewritten by the expansion.
        conn.execute_batch(include_str!("migrations/expansion.sql"))?;
        // Ratings tables made before the NFO label was kept beside a manual
        // rating gain its columns; adding nullable columns rewrites nothing.
        // Each column is checked on its own, in one transaction.
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for (column, definition) in [
            (
                "nfo_label",
                "TEXT CHECK(nfo_label IS NULL OR length(nfo_label) BETWEEN 1 AND 32)",
            ),
            ("nfo_age", "INTEGER CHECK(nfo_age BETWEEN 0 AND 21)"),
        ] {
            let present: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('ovl_item_ratings') WHERE name=?)",
                [column],
                |row| row.get(0),
            )?;
            if !present {
                tx.execute_batch(&format!(
                    "ALTER TABLE ovl_item_ratings ADD COLUMN {column} {definition}"
                ))?;
            }
        }
        // Recordings tables made before each noted its folder gain the column.
        let present: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('ovl_recordings') WHERE name='folder')",
            [],
            |row| row.get(0),
        )?;
        if !present {
            tx.execute_batch(
                "ALTER TABLE ovl_recordings ADD COLUMN folder TEXT CHECK(folder IS NULL OR length(folder) BETWEEN 1 AND 4096)",
            )?;
        }
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS ovl_recordings_folder ON ovl_recordings(folder) WHERE file IS NOT NULL",
        )?;
        tx.commit()?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let indexed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='ovl_browse_order')",
            [],
            |row| row.get(0),
        )?;
        if !indexed {
            tx.execute_batch(include_str!("migrations/browse_order.sql"))?;
        }
        tx.commit()?;
        crate::search::init(&conn)?;
        match overlapping_library_roots(&conn) {
            Ok(overlaps) => {
                for (library_id, overlapping_library_id) in overlaps {
                    tracing::warn!(
                        library_id,
                        overlapping_library_id,
                        "overlapping registered library roots"
                    );
                }
            }
            Err(error) => tracing::warn!(%error, "could not inspect registered library roots"),
        }
        // SQLite's lower() folds ASCII only; music search matches metadata with
        // Rust's Unicode lowercase on both sides.
        conn.create_scalar_function(
            "ovl_lower",
            1,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8
                | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                use rusqlite::types::ValueRef;
                Ok(match ctx.get_raw(0) {
                    ValueRef::Null => None,
                    ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
                        Some(String::from_utf8_lossy(bytes).to_lowercase())
                    }
                    ValueRef::Integer(value) => Some(value.to_string()),
                    ValueRef::Real(value) => Some(value.to_string()),
                })
            },
        )?;
        let (tx, mut rx) = mpsc::channel::<Option<Job>>(64);
        let worker = std::thread::Builder::new()
            .name("ovl-sqlite".into())
            .spawn(move || {
                while let Some(Some(job)) = rx.blocking_recv() {
                    job(&mut conn);
                }
            })?;
        Ok(Self {
            tx,
            stopping: Arc::new(AtomicBool::new(false)),
            worker: Arc::new(tokio::sync::Mutex::new(Some(worker))),
        })
    }
    pub async fn call<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    {
        if self.stopping.load(Ordering::Acquire) {
            return Err(Error::new(503, "database stopping"));
        }
        let (tx, rx) = oneshot::channel();
        let queued = Instant::now();
        self.tx
            .try_send(Some(Box::new(move |conn| {
                tracing::debug!(
                    wait_us = queued.elapsed().as_micros() as u64,
                    "database admitted"
                );
                let _ = tx.send(f(conn));
            })))
            .map_err(|_| Error::new(503, "database busy; retry shortly"))?;
        rx.await
            .map_err(|_| Error::new(503, "database worker unavailable"))?
    }

    /// Drain admitted jobs, close SQLite and join its owner before releasing the
    /// application directory lock. All clones reject new work after shutdown.
    pub async fn shutdown(&self) -> Result<()> {
        let mut worker = self.worker.lock().await;
        if let Some(handle) = worker.take() {
            self.stopping.store(true, Ordering::Release);
            let _ = self.tx.send(None).await;
            tokio::task::spawn_blocking(move || handle.join())
                .await
                .map_err(|_| Error::new(500, "database shutdown failed"))?
                .map_err(|_| Error::new(500, "database worker panicked"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_overlaps_report_ids_without_accessing_or_changing_mounts() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema.sql")).unwrap();
        for (id, path) in [
            (1, "/not-mounted/movies/foreign"),
            (2, "/not-mounted/movies-old"),
            (3, "/not-mounted/movies"),
            (4, "/not-mounted/movies/foreign/"),
            (5, "/not-mounted/movies/foreign/classics"),
        ] {
            conn.execute("INSERT INTO libraries(id,name,path,kind,offline) VALUES(?1,'Fixture',?2,'movie',1)", (id,path)).unwrap();
        }
        conn.execute(
            "INSERT INTO libraries(id,name,path,kind) VALUES(6,'Malformed',x'ff','movie')",
            [],
        )
        .unwrap();
        let before = conn.total_changes();
        assert_eq!(
            overlapping_library_roots(&conn).unwrap(),
            vec![(1, 3), (4, 1), (5, 1)]
        );
        assert_eq!(conn.total_changes(), before);
    }
}
