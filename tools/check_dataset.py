"""Check an archived sweep against a desktop CSV with an independent PyArrow reader.

Usage: python tools/check_dataset.py RUN_DIRECTORY SWEEP.csv
Requires pyarrow. The checker reads existing files only.
"""
import argparse
import csv
import hashlib
import json
import math
from collections import Counter
from pathlib import Path

import pyarrow as pa
import pyarrow.parquet as pq


def check(directory: Path, csv_path: Path) -> None:
    manifest = json.loads((directory / "manifest.json").read_bytes())
    assert manifest["schema"] == "wl.dataset-run.v1"
    assert manifest["evidence"] == "simulation"
    assert manifest["visibility"] == "private"
    assert manifest["license"] == "unspecified"
    inputs = json.loads((directory / "input.json").read_bytes())
    mode = "charge" if inputs.get("charge") is not None else "polarity"
    assert manifest["study"]["zvs_mode"] == mode
    assert manifest["study"]["foil"] == (inputs.get("foil") is not None)
    for filename in ("input.json", "points.parquet"):
        data = (directory / filename).read_bytes()
        entry = manifest["files"][filename]
        assert len(data) == entry["bytes"]
        assert hashlib.sha256(data).hexdigest() == entry["sha256"]
    table = pq.ParquetFile(directory / "points.parquet").read()
    assert table.schema.metadata[b"wl.schema"] == b"wl.dab-sweep-table.v1"
    assert table.num_columns == 44
    for name, unit in (("target_kw", "kW"), ("frequency_khz", "kHz"),
                       ("leakage_uh", "µH"), ("peak_a", "A"), ("foil_copper_w", "W")):
        assert table.schema.field(name).metadata[b"unit"].decode() == unit
    with csv_path.open(encoding="utf-8", newline="") as file:
        expected = list(csv.DictReader(file))
    study = manifest["study"]
    assert len(expected) == table.num_rows == study["rows"] > 0
    assert list(expected[0]) == table.column_names[1:1 + len(expected[0])]
    for field in table.schema:
        for i, value in enumerate(table[field.name].to_pylist()):
            if field.name == "row_index":
                assert value == i
                continue
            # The CSV omits the optional foil columns entirely in an SPS-only run.
            text = expected[i].get(field.name, "")
            where = (i, field.name, text, value)
            if not text:
                assert value is None, where
            elif pa.types.is_floating(field.type):
                assert math.isclose(value, float(text), rel_tol=1e-9, abs_tol=1e-10), where
            elif pa.types.is_boolean(field.type):
                assert str(value).lower() == text, where
            else:
                assert str(value) == text, where
    counts = Counter(table["status"].to_pylist())
    for status, key in (("PASS", "passed"), ("PEAK_LIMIT", "peak_limit"),
                        ("NO_PHASE_BRACKET", "unreachable")):
        assert counts[status] == study[key]
    print(f"{directory.name} verified with PyArrow {pa.__version__}, "
          f"{table.num_rows} rows × {table.num_columns} columns, {dict(counts)}")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O to enable data checks.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    parser.add_argument("csv", type=Path)
    args = parser.parse_args()
    check(args.run, args.csv)
