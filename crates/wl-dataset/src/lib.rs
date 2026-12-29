//! Local, immutable DAB sweep archives. Completed run directories can be
//! copied between machines. The SQLite catalog is a derived, local index.
use arrow_array::{Array, Float64Array, StringArray};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};
use wl_data::RecordBatch;
use wl_provenance::{invalid, Manifest, MANIFEST};
use wl_storage::Catalog;
pub use wl_storage::Run;
pub use wl_studio::circuit::sweep::{Input, Output};

const INPUT: &str = "input.json";
const TABLE: &str = "points.parquet";
const INPUT_LIMIT: u64 = wl_studio::REQUEST_LIMIT as u64;
const FILES: &[(&str, u64)] = &[(INPUT, INPUT_LIMIT), (TABLE, 16 * 1024 * 1024)];

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Study {
    model: String,
    input_schema: String,
    table_schema: String,
    mode: String,
    zvs_mode: String,
    foil: bool,
    rows: usize,
    passed: usize,
    peak_limit: usize,
    unreachable: usize,
}

impl Study {
    fn describe(input: &Input, batch: &RecordBatch) -> io::Result<Self> {
        let status = batch
            .column_by_name("status")
            .and_then(|a| a.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| invalid("Missing status column"))?;
        let mut result = Self {
            model: if input.foil.is_some() {
                "dab-sps-foil-v1"
            } else {
                "dab-sps-v1"
            }
            .into(),
            input_schema: input.schema.clone(),
            table_schema: wl_data::SCHEMA.into(),
            mode: if input.circuit.graph.manual_phase {
                "phase"
            } else {
                "power"
            }
            .into(),
            zvs_mode: if input.charge.is_some() {
                "charge"
            } else {
                "polarity"
            }
            .into(),
            foil: input.foil.is_some(),
            rows: batch.num_rows(),
            passed: 0,
            peak_limit: 0,
            unreachable: 0,
        };
        for item in status {
            match item {
                Some("PASS") => result.passed += 1,
                Some("PEAK_LIMIT") => result.peak_limit += 1,
                Some("NO_PHASE_BRACKET") => result.unreachable += 1,
                _ => return Err(invalid("Unknown SPS result status")),
            }
        }
        Ok(result)
    }
}

fn entry(manifest: Manifest<Study>, manifest_sha256: String) -> Run {
    let s = manifest.study;
    Run {
        id: manifest.run_id,
        created_ms: manifest.created_ms,
        model: s.model,
        rows: s.rows,
        passed: s.passed,
        peak_limit: s.peak_limit,
        unreachable: s.unreachable,
        input_sha256: manifest.files[INPUT].sha256.clone(),
        manifest_sha256,
    }
}

pub fn read_input(path: &Path) -> io::Result<Input> {
    let bytes = wl_provenance::read_file(path, INPUT_LIMIT)?;
    let input: Input = serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    input.validate().map_err(invalid)?;
    Ok(input)
}

/// Store a completed solver snapshot, never a selection or filtered view.
/// A failed write cannot make a partial run visible in the catalog.
pub fn archive(root: &Path, input: &Input, output: &Output) -> io::Result<Run> {
    let data = wl_data::batch(input, output)?;
    let study = Study::describe(input, &data)?;
    let json = serde_json::to_vec(input)?;
    if json.len() as u64 > INPUT_LIMIT || serde_json::from_slice::<Input>(&json)? != *input {
        return Err(invalid("Input cannot be replayed by wl-engine"));
    }
    let mut catalog = Catalog::open_with(root, || discover(root))?;
    let (id, dir) = catalog.reserve()?;
    let mut file = File::create_new(dir.join(INPUT))?;
    file.write_all(&json)?;
    file.sync_all()?;
    drop(file);
    wl_data::write_parquet(&dir.join(TABLE), &data)?;
    let (manifest, digest) = wl_provenance::seal(&dir, &id, study, FILES)?;
    let run = entry(manifest, digest);
    catalog.insert(&run).map_err(|e| {
        io::Error::other(format!(
            "Run {id} saved, catalog update failed. Run dataset reindex to recover it. {e}"
        ))
    })?;
    Ok(run)
}

/// Run the same input schema accepted by the native DAB sweep solver.
pub fn create(root: &Path, case: &Path) -> io::Result<Run> {
    let input = read_input(case)?;
    let output = input.solve(|_, _| true).map_err(invalid)?;
    archive(root, &input, &output)
}

/// Browsing an unused path should not create a database or a directory.
pub fn list(root: &Path) -> io::Result<Vec<Run>> {
    if !root.join("catalog.sqlite").try_exists()? {
        if root.join("runs").try_exists()? {
            return Err(invalid(
                "Missing catalog. Run dataset reindex to restore the library.",
            ));
        }
        return Ok(vec![]);
    }
    Catalog::reader(root)?.list()
}

struct Snapshot {
    run: Run,
    input: Input,
    table: RecordBatch,
}

fn read_run(dir: &Path) -> io::Result<Snapshot> {
    let (manifest, digest) = wl_provenance::verify::<Study>(dir, FILES)?;
    let input = read_input(&dir.join(INPUT))?;
    let table = wl_data::read_parquet(&dir.join(TABLE))?;
    wl_data::validate_batch(&input, &table)?;
    if manifest.study != Study::describe(&input, &table)? {
        return Err(invalid("Manifest disagrees with archived table or input"));
    }
    Ok(Snapshot {
        run: entry(manifest, digest),
        input,
        table,
    })
}

/// Read a self-contained run without requiring a catalog on this machine.
pub fn inspect(dir: &Path) -> io::Result<Run> {
    Ok(read_run(dir)?.run)
}

fn checked(root: &Path, id: &str) -> io::Result<Snapshot> {
    let dir = wl_storage::run_dir(root, id)?;
    if !root.join("catalog.sqlite").try_exists()? {
        return Err(invalid(
            "Missing catalog. Run dataset reindex to restore the library.",
        ));
    }
    let indexed = Catalog::reader(root)?
        .get(id)?
        .ok_or_else(|| invalid("Run missing from catalog"))?;
    let loaded = read_run(&dir)?;
    if loaded.run != indexed {
        return Err(invalid("Run or manifest differs from catalog"));
    }
    Ok(loaded)
}

/// Check identity, file digests, column types, units, rows and status counts.
pub fn verify(root: &Path, id: &str) -> io::Result<Run> {
    Ok(checked(root, id)?.run)
}

/// Recompute every row and compare all columns, including optional studies.
/// Float tolerance is expressed in each column's own unit. Non-floats and
/// null positions must agree exactly.
pub fn replay(root: &Path, id: &str) -> io::Result<Run> {
    let snapshot = checked(root, id)?;
    let computed = snapshot.input.solve(|_, _| true).map_err(invalid)?;
    let new = wl_data::batch(&snapshot.input, &computed)?;
    for (i, original) in snapshot.table.columns().iter().enumerate() {
        let candidate = new.column(i);
        if original == candidate {
            continue;
        }
        let field = new.schema().field(i).name().clone();
        if let (Some(a), Some(b)) = (
            original.as_any().downcast_ref::<Float64Array>(),
            candidate.as_any().downcast_ref::<Float64Array>(),
        ) {
            for (row, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                let same = match (x, y) {
                    (Some(x), Some(y)) => (x - y).abs() <= 1e-10 + 1e-9 * x.abs().max(y.abs()),
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    return Err(invalid(format!("Replay mismatch at row {row}, {field}")));
                }
            }
        } else {
            return Err(invalid(format!("Replay mismatch in {field}")));
        }
    }
    Ok(snapshot.run)
}

/// Verify complete runs while the catalog writer lock is held. An invalid
/// completed run aborts the transaction. Never delete incomplete directories.
pub fn reindex(root: &Path) -> io::Result<Vec<Run>> {
    if !root.join("runs").is_dir() {
        return Err(invalid("No runs directory to index"));
    }
    Catalog::rebuild(root, || discover(root))
}

fn discover(root: &Path) -> io::Result<Vec<Run>> {
    let mut rows = Vec::new();
    for f in fs::read_dir(root.join("runs"))? {
        let f = f?;
        let Some(id) = f.file_name().to_str().map(String::from) else {
            continue;
        };
        if !id.starts_with("run-") {
            continue;
        }
        let dir = wl_storage::run_dir(root, &id)?;
        match dir.join(MANIFEST).symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        let run = inspect(&dir).map_err(|e| invalid(format!("{id}: {e}")))?;
        if run.id != id {
            return Err(invalid(format!("Run ID mismatch in {id}")));
        }
        rows.push(run);
    }
    Ok(rows)
}
