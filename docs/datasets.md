# Local DAB sweep datasets

[中文版操作说明](../desktop/README.md#归档与复算扫描) · [English walkthrough](../README.md#archive-a-dab-sweep) · [Example input](../fixtures/dab/v1/operating.json)

A run captures the solver inputs and every operating point from one DAB sweep. The desktop and CLI use the same Rust archive and solver code. Saving a design and archiving a calculation are separate actions. Editing the design later leaves the archive unchanged.

## Try the 100 kW case

From the repository root, run the following commands in a POSIX shell. On Windows the executable is `target\debug\wl-cli.exe`. The desktop app and CLI work offline after building. Rust builds SQLite from bundled sources using the platform C toolchain.

```sh
cargo build --locked -p wl-cli
lib=runs/example.wldata
target/debug/wl-cli dataset create fixtures/dab/v1/operating.json --out "$lib"
target/debug/wl-cli dataset list "$lib"
```

Copy the full `id` from the JSON output. The desktop displays its short suffix and shows the full ID when you hover over a row.

```sh
id='replace-with-the-full-run-id'
target/debug/wl-cli dataset verify "$lib" "$id"
target/debug/wl-cli dataset replay "$lib" "$id"
target/debug/wl-cli dataset inspect "$lib/runs/$id"
```

The example has 270 rows. The fixed-parameter model finds 143 points within the primary peak current limit, 94 above it and 33 without a bracketed solution. The total includes all three outcomes. A successful replay means the current solver reproduces the stored values within the comparison rules below. A separate experiment is needed to assess accuracy against hardware.

To use your own design, choose **DAB sweep → Sweep input JSON** and pass the resulting file to `dataset create`, or choose **Datasets → Archive run** after solving. The CLI computes its own result. The desktop archives the current completed result even when the table is filtered. It disables saving while a sweep is running or the inputs have changed. **Copy folder** copies the selected run's directory to the clipboard.

## Files and ownership

```text
DAB study.wlproj
DAB study.wldata/
  catalog.sqlite
  runs/
    run-<milliseconds>-<random suffix>/
      input.json
      points.parquet
      manifest.json
```

| Item | Purpose |
| --- | --- |
| `.wlproj` | Editable design and view settings. The archive can be moved separately. |
| `catalog.sqlite` | Local history sorted by time and ID, including counts and input and manifest digests. It can be rebuilt from the run directories. |
| `input.json` | Serialized `wl.dab-sweep.v1` input, including transformer window, circuit, axes and optional model settings. Limit 256 KiB. The digest covers the archived bytes, which can differ in formatting from an exported JSON file. |
| `points.parquet` | Snappy-compressed Arrow table. Limit 16 MiB, 1–4096 rows and up to 24 values per axis. |
| `manifest.json` | `wl.dataset-run.v1`, limited to 64 KiB. Records the ID, time in Unix milliseconds, build information, model settings, counts, file sizes and SHA-256 digests. |

`build` records the compiler, target, engine package version and a source digest over selected Rust sources, manifests and the lockfile. Git commit and dirty state are recorded at build time when available. Repeated archives of one input get different IDs. Retain the source revision and any local changes for future reproduction.

Every generated manifest marks `evidence` as `simulation`, `visibility` as `private` and `license` as `unspecified`. No upload occurs. These fields describe the data and its intended use. File access follows local filesystem permissions. Before distributing a dataset, review the circuit and magnetic geometry for confidential information, check redistribution rights and supply a license and model limitations in a separate release document. The checksums detect inconsistencies. They do not authenticate the publisher.

## Read the table

The Arrow schema and Parquet footer identify `wl.schema = wl.dab-sweep-table.v1`. The [column definitions](../crates/wl-data/src/lib.rs) give all 44 names, types, units and nullability. Numeric fields carry `unit` metadata, including `1` for dimensionless values. Physical quantities use Float64. The row index and harmonic cutoff use UInt32.

| Columns | Interpretation |
| --- | --- |
| `row_index`, `schema`, `source`, `mode` | Zero-based order, original solver output schema (v1 or v2), `simulation` and `POWER` or `PHASE`. Pair the index with the run ID when combining runs. |
| `vin_v`, `vout_v`, `frequency_khz`, `target_kw`, `requested_phase_deg` | Cartesian product in input order with the demand axis changing fastest. Only the requested demand column is populated. Phase control supports negative power. |
| `ratio`, `leakage_uh`, `series_uh`, `resistance_mohm`, `peak_limit_a` | Transformer and circuit parameters referred to the primary. Series inductance includes leakage. |
| `status`, `phase_deg`, `peak_a`, `margin_a`, `rms_a`, `pout_w`, `pin_w`, `p90_w` | Fixed-parameter model. `PASS` and `PEAK_LIMIT` concern only the primary current limit. `NO_PHASE_BRACKET` leaves the solution fields null. Power at 90° stays available. |
| `primary_pf`, `secondary_pf`, `dead_ns`, `zvs_*` | The manifest records `zvs_mode` as `polarity` or `charge`. Solved points include switching screens in both modes. Capacitances and dead time apply only to charge estimation. |
| `temperature_c`, `max_order`, `foil_*`, `peak_limit_sensitive` | Optional frequency-dependent winding comparison. `foil_status` is null when disabled. When enabled it is `UNREACHABLE`, `BAND_LIMITED` or `BAND_PEAK_LIMIT`. Check this column independently of `status`. |

Keep nulls distinct from measured or computed zeros. For example, counting unsolved points as zero-current solutions would bias a training set. Use the stored mode and status fields when selecting a training target. Catalog counts always describe the fixed-parameter model.

Python is optional. With PyArrow installed, read a single run like this.

```python
from collections import Counter
from pathlib import Path

import pyarrow.parquet as pq

run = next(Path("runs/example.wldata/runs").glob("run-*/points.parquet"))
table = pq.ParquetFile(run).read()
print(table.schema.metadata[b"wl.schema"])
print(table.schema.field("peak_a").metadata[b"unit"])
print(Counter(table["status"].to_pylist()))
```

For an independent serialization check, export **Sweep results CSV** from the same completed desktop sweep. The [checker](../tools/check_dataset.py) compares all columns, row order, nulls, representative units, counts and file digests.

```sh
python tools/check_dataset.py "$lib/runs/$id" path/to/matching-sweep.csv
```

## Verify, move or recover a run

- **Verify files** (`dataset verify`) checks the catalog entry, manifest, input and table digests, types and units, ordered grid, status counts and consistency rules. `dataset inspect` checks a standalone run directory without consulting a catalog.
- **Recompute** (`dataset replay`) first verifies the archive, then solves its input with the current engine. Boolean, integer, string and null positions must match exactly. Float values must satisfy `abs(a - b) <= 1e-10 + 1e-9 * max(abs(a), abs(b))` in the column's unit.
- Each archive creates a fresh directory. The writer finishes the input and table before renaming the temporary manifest to `manifest.json`. It then updates the catalog. A crash after the rename can leave a completed directory outside the index.
- To move a run, copy the completed directory with its original ID under the destination's `runs/` directory. Run the command below and refresh **Datasets**. Use the same procedure for a missing index. Back up a corrupt SQLite file separately before attempting recovery. An unrelated database or unsupported catalog version is rejected.

```sh
target/debug/wl-cli dataset reindex "$lib"
```

Reindexing checks all completed `run-*` directories in one writer transaction. It skips directories missing the final manifest and keeps all original files. A damaged completed run aborts the rebuild. Restore the damaged files from backup, or move the affected directory outside `runs/` for investigation, then retry. The old index remains intact if it existed. A failed first rebuild cannot expose a valid empty index.

## Implementation scope

[wl-data](../crates/wl-data) defines the Arrow table. [wl-storage](../crates/wl-storage) manages local directories and SQLite. [wl-provenance](../crates/wl-provenance) seals and checks files. [wl-dataset](../crates/wl-dataset) connects these pieces to the DAB solver. `ChunkStore` reserves an interface for future large field arrays. Zarr, instrument acquisition and remote publication are outside this version. The existing waveform exports and `wl-cli run` bundles keep their original formats.
