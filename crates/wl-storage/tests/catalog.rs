use rusqlite::Connection;
use std::{fs, io, time::Duration};
use tempfile::tempdir;
use wl_storage::{run_dir, Catalog, Run};

fn sample(id: &str, created_ms: i64) -> Run {
    Run {
        id: id.into(),
        created_ms,
        model: "wl.dab-sweep.v1".into(),
        rows: 6,
        passed: 3,
        peak_limit: 2,
        unreachable: 1,
        input_sha256: "01".repeat(32),
        manifest_sha256: "fe".repeat(32),
    }
}

#[test]
fn independent_directories_and_persistent_catalog() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("算例 1");
    let mut db = Catalog::open(&root).unwrap();
    let (first, path) = db.reserve().unwrap();
    fs::write(path.join("input.json"), "first").unwrap();
    let (second, other) = db.reserve().unwrap();
    assert_ne!(first, second);
    assert_eq!(path, db.run_dir(&first).unwrap());
    assert_eq!(
        other,
        run_dir(&root.canonicalize().unwrap(), &second).unwrap()
    );
    assert!(other.read_dir().unwrap().next().is_none());
    assert!(db.list().unwrap().is_empty());

    let early = sample(&first, 100);
    let late = sample(&second, 110);
    db.insert(&late).unwrap();
    db.insert(&early).unwrap();
    db.insert(&early).unwrap();
    assert_eq!(
        db.insert(&sample(&first, 200)).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    drop(db);
    let db = Catalog::open(&root).unwrap();
    assert_eq!(db.get(&first).unwrap(), Some(early.clone()));
    assert_eq!(db.get("missing").unwrap(), None);
    assert_eq!(db.list().unwrap(), [late, early]);
    assert_eq!(
        fs::read_to_string(path.join("input.json")).unwrap(),
        "first"
    );
}

#[test]
fn rebuild_reserves_writer_before_scan_and_rolls_back_on_errors() {
    let root = tempdir().unwrap();
    let mut db = Catalog::open(root.path()).unwrap();
    let old = sample("early", 10);
    let new = sample("later", 20);
    db.insert(&old).unwrap();
    assert!(Catalog::rebuild(root.path(), || Err(io::Error::other("invalid manifest"))).is_err());
    for bad in [
        new.clone(), // duplicate id
        Run {
            rows: 4,
            ..old.clone()
        },
        Run {
            input_sha256: "z".repeat(64),
            ..old.clone()
        },
    ] {
        assert!(Catalog::rebuild(root.path(), || Ok(vec![new.clone(), bad])).is_err());
        assert_eq!(db.list().unwrap(), std::slice::from_ref(&old));
    }

    // No race-dependent sleeps: immediately test for the competing write lock.
    let other = Connection::open(root.path().join("catalog.sqlite")).unwrap();
    other.busy_timeout(Duration::ZERO).unwrap();
    let loaded = Catalog::rebuild(root.path(), || {
        assert!(other.execute_batch("BEGIN IMMEDIATE").is_err());
        let prior: String = other
            .query_row("SELECT id FROM runs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(prior, old.id);
        Ok(vec![new.clone()])
    })
    .unwrap();
    other.execute_batch("BEGIN IMMEDIATE; COMMIT;").unwrap();
    assert_eq!(loaded, [new]);
    assert_eq!(db.list().unwrap(), loaded);
}

#[test]
fn do_not_claim_other_databases_or_unknown_versions() {
    let root = tempdir().unwrap();
    let file = root.path().join("catalog.sqlite");
    let other = Connection::open(&file).unwrap();
    other
        .execute_batch("CREATE TABLE labs (id TEXT); INSERT INTO labs VALUES ('lab1');")
        .unwrap();
    assert!(Catalog::open(root.path()).is_err());
    let id: String = other
        .query_row("SELECT id FROM labs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(id, "lab1");
    assert!(!root.path().join("runs").exists());
    let another = tempdir().unwrap();
    drop(Catalog::open(another.path()).unwrap());
    let newer = Connection::open(another.path().join("catalog.sqlite")).unwrap();
    newer.pragma_update(None, "user_version", 2).unwrap();
    assert!(Catalog::open(another.path()).is_err());
}

#[test]
fn run_paths_reject_ambiguous_or_external_ids() {
    let root = tempdir().unwrap();
    let mut db = Catalog::open(root.path()).unwrap();
    for id in [
        "",
        ".",
        "..",
        "/tmp",
        "a/b",
        "a\\b",
        "C:",
        "x\0y",
        "x y",
        &"a".repeat(129),
    ] {
        assert_eq!(
            db.run_dir(id).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(db.insert(&sample(id, 1)).is_err());
    }
    assert!(db.list().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn reject_database_and_directory_links() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let target = tempdir().unwrap();
    let db = Catalog::open(root.path()).unwrap();
    let runs = root.path().join("runs");
    symlink(target.path(), runs.join("moved")).unwrap();
    assert!(db.run_dir("moved").is_err());
    fs::rename(&runs, root.path().join("previous")).unwrap();
    symlink(target.path(), &runs).unwrap();
    assert!(db.reserve().is_err());
    assert!(Catalog::open(root.path()).is_err());
    assert!(target.path().read_dir().unwrap().next().is_none());

    symlink(
        root.path().join("catalog.sqlite"),
        target.path().join("catalog.sqlite"),
    )
    .unwrap();
    assert!(Catalog::open(target.path()).is_err());
}
