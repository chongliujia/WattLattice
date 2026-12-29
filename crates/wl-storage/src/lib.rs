//! A local run library. The files in each completed run are authoritative.
//! SQLite stores a replaceable index. No run directory is ever reused.
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Boundary for future chunked field storage. Coordinates are chunk indices
/// in array dimension order. The caller owns the array metadata and codec.
pub trait ChunkStore {
    fn read_chunk(&self, array: &str, index: &[u64]) -> io::Result<Option<Vec<u8>>>;
    /// Store exactly one encoded chunk, failing if the key already exists.
    fn create_chunk(&self, array: &str, index: &[u64], bytes: &[u8]) -> io::Result<()>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Run {
    pub id: String,
    pub created_ms: i64,
    pub model: String,
    pub rows: usize,
    pub passed: usize,
    pub peak_limit: usize,
    pub unreachable: usize,
    pub input_sha256: String,
    pub manifest_sha256: String,
}

pub struct Catalog {
    root: PathBuf,
    db: Connection,
}

const APPLICATION: i32 = i32::from_be_bytes(*b"WLST");
const VERSION: i32 = 1;
const SELECT: &str = "SELECT id,created_ms,model,rows,passed,peak_limit,unreachable,
                       input_sha256,manifest_sha256 FROM runs";

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Read,
    Write,
    Rebuild,
}

fn initialize(
    db: &mut Connection,
    access: Access,
    runs: &Path,
    load: impl FnOnce() -> io::Result<Vec<Run>>,
) -> io::Result<()> {
    let writable = access != Access::Read;
    db.busy_timeout(Duration::from_secs(5))
        .map_err(io::Error::other)?;
    let mode = if writable {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    };
    let tx = db
        .transaction_with_behavior(mode)
        .map_err(io::Error::other)?;
    let app: i32 = tx
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(io::Error::other)?;
    let version: i32 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(io::Error::other)?;
    let fresh = writable
        && app == 0
        && version == 0
        && tx
            .query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(io::Error::other)?;
    if fresh {
        tx.pragma_update(None, "application_id", APPLICATION)
            .map_err(io::Error::other)?;
        tx.pragma_update(None, "user_version", VERSION)
            .map_err(io::Error::other)?;
        tx.execute_batch(
            "CREATE TABLE runs (
                id TEXT PRIMARY KEY NOT NULL,
                created_ms INTEGER NOT NULL CHECK(created_ms >= 0),
                model TEXT NOT NULL CHECK(length(model) > 0),
                rows INTEGER NOT NULL CHECK(rows > 0),
                passed INTEGER NOT NULL CHECK(passed >= 0),
                peak_limit INTEGER NOT NULL CHECK(peak_limit >= 0),
                unreachable INTEGER NOT NULL CHECK(unreachable >= 0),
                input_sha256 TEXT NOT NULL CHECK(length(input_sha256) = 64 AND input_sha256 NOT GLOB '*[^a-f0-9]*'),
                manifest_sha256 TEXT NOT NULL CHECK(length(manifest_sha256) = 64 AND manifest_sha256 NOT GLOB '*[^a-f0-9]*'),
                CHECK(rows = passed + peak_limit + unreachable)
             ) STRICT;
             CREATE INDEX runs_recent ON runs(created_ms DESC, id DESC);",
        ).map_err(io::Error::other)?;
    } else if app != APPLICATION || version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "foreign or unsupported dataset catalog",
        ));
    } else {
        tx.prepare(SELECT).map_err(io::Error::other)?;
    }
    if fresh && access == Access::Write {
        fs::create_dir_all(runs)?;
    }
    directory(runs)?;
    // Keep discovery, schema creation and publication in the same transaction.
    // A failed first rebuild may leave a file, but never a valid empty index.
    if fresh || access == Access::Rebuild {
        let rows = load()?;
        tx.execute("DELETE FROM runs", [])
            .map_err(io::Error::other)?;
        for run in &rows {
            add(&tx, run)?;
        }
    }
    tx.commit().map_err(io::Error::other)
}

fn decode(row: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: row.get(0)?,
        created_ms: row.get(1)?,
        model: row.get(2)?,
        rows: row.get(3)?,
        passed: row.get(4)?,
        peak_limit: row.get(5)?,
        unreachable: row.get(6)?,
        input_sha256: row.get(7)?,
        manifest_sha256: row.get(8)?,
    })
}

fn lookup(db: &Connection, id: &str) -> io::Result<Option<Run>> {
    check_id(id)?;
    db.query_row(&format!("{SELECT} WHERE id=?1"), [id], decode)
        .optional()
        .map_err(io::Error::other)
}

fn add(db: &Connection, run: &Run) -> io::Result<()> {
    check_id(&run.id)?;
    db.prepare_cached(
        "INSERT INTO runs(id,created_ms,model,rows,passed,peak_limit,unreachable,input_sha256,manifest_sha256)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
    ).map_err(io::Error::other)?.execute(params![
        run.id, run.created_ms, run.model, run.rows, run.passed, run.peak_limit, run.unreachable,
        run.input_sha256, run.manifest_sha256,
    ]).map_err(io::Error::other)?;
    Ok(())
}

fn check_id(id: &str) -> io::Result<()> {
    if id.is_empty()
        || id.len() > 128
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid run ID",
        ));
    }
    Ok(())
}

fn directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Windows directory junctions also redirect filesystem operations.
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected directory reparse point",
            ));
        }
    }
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a directory without links",
        ));
    }
    Ok(())
}

/// Resolve an existing directory, including during a catalog rebuild. The
/// caller checks the individual files against the run's manifest.
pub fn run_dir(root: &Path, id: &str) -> io::Result<PathBuf> {
    check_id(id)?;
    directory(root)?;
    let runs = root.join("runs");
    directory(&runs)?;
    let path = runs.join(id);
    directory(&path)?;
    Ok(path)
}

impl Catalog {
    /// Open a local library, initializing an empty database on first use.
    pub fn open(root: &Path) -> io::Result<Self> {
        Self::open_with(root, || {
            if fs::read_dir(root.join("runs"))?.next().is_some() {
                return Err(io::Error::other("existing runs require catalog recovery"));
            }
            Ok(vec![])
        })
    }

    /// Restore existing run directories when the index is missing or empty.
    pub fn open_with(
        root: &Path,
        recover: impl FnOnce() -> io::Result<Vec<Run>>,
    ) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        Self::connect(root, Access::Write, recover)
    }

    /// Hold the writer lock across enumeration and publication. A concurrent
    /// insert either precedes the scan or follows its commit.
    pub fn rebuild(
        root: &Path,
        load: impl FnOnce() -> io::Result<Vec<Run>>,
    ) -> io::Result<Vec<Run>> {
        Self::connect(root, Access::Rebuild, load)?.list()
    }

    /// Read an existing index without ever creating files or adopting an empty database.
    pub fn reader(root: &Path) -> io::Result<Self> {
        Self::connect(root, Access::Read, || Ok(vec![]))
    }

    fn connect(
        root: &Path,
        access: Access,
        load: impl FnOnce() -> io::Result<Vec<Run>>,
    ) -> io::Result<Self> {
        let writable = access != Access::Read;
        directory(root)?;
        let root = root.canonicalize()?;
        let file = root.join("catalog.sqlite");
        match fs::symlink_metadata(&file) {
            Ok(meta) if !meta.is_file() => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "catalog must be a regular file",
                ))
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let flags = if writable {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let mut db = Connection::open_with_flags(file, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)
            .map_err(io::Error::other)?;
        initialize(&mut db, access, &root.join("runs"), load)?;
        Ok(Self { root, db })
    }

    /// Allocate a fresh, empty directory. Nothing appears in the catalog
    /// until the caller finishes the files and calls insert.
    pub fn reserve(&self) -> io::Result<(String, PathBuf)> {
        if self
            .db
            .is_readonly(rusqlite::MAIN_DB)
            .map_err(io::Error::other)?
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "read-only catalog",
            ));
        }
        let runs = self.root.join("runs");
        directory(&self.root)?;
        directory(&runs)?;
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis();
        loop {
            let token: String = self
                .db
                .query_row("SELECT lower(hex(randomblob(8)))", [], |r| r.get(0))
                .map_err(io::Error::other)?;
            let id = format!("run-{millis}-{token}");
            let path = runs.join(&id);
            match fs::create_dir(&path) {
                Ok(()) => return Ok((id, path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    pub fn run_dir(&self, id: &str) -> io::Result<PathBuf> {
        run_dir(&self.root, id)
    }

    pub fn list(&self) -> io::Result<Vec<Run>> {
        let mut statement = self
            .db
            .prepare(&format!("{SELECT} ORDER BY created_ms DESC,id DESC"))
            .map_err(io::Error::other)?;
        let rows = statement.query_map([], decode).map_err(io::Error::other)?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(io::Error::other)
    }

    pub fn get(&self, id: &str) -> io::Result<Option<Run>> {
        lookup(&self.db, id)
    }

    /// A rebuild may already have indexed this completed run. Permit exact
    /// retries while rejecting two different manifests under the same ID.
    pub fn insert(&mut self, run: &Run) -> io::Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(io::Error::other)?;
        match lookup(&tx, &run.id)? {
            Some(old) if old != *run => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "run ID already indexed with different metadata",
                ))
            }
            Some(_) => {}
            None => add(&tx, run)?,
        }
        tx.commit().map_err(io::Error::other)
    }
}
