#!/usr/bin/env python3
"""Check a desktop foil sweep against single-point FEM and independent SPS calculations."""
import argparse
import cmath
from collections import Counter
from copy import deepcopy
import csv
import io
import json
import math
import os
from pathlib import Path
import subprocess

import check_coupled as ac
import check_dab_sweep as dab
from check_circuit import close, require


ENGINE = ac.TARGET / "debug" / ("wl-engine.exe" if os.name == "nt" else "wl-engine")
SCHEMA = "wl.dab-sweep-results.v2"
FIELDS = ("phase_deg", "peak_a", "rms_a", "copper_w", "pin_w", "pout_w", "external_w", "balance_w")
COLUMNS = (*dab.COLUMNS, "temperature_c", "max_order", "foil_status",
           *("foil_" + k for k in FIELDS), "peak_limit_sensitive")


def run(engine, request):
    return json.loads(subprocess.check_output([engine], input=ac.encode(request), timeout=180))


def check_csv(source, out, baseline, path):
    """Project the unchanged columns back to v1 for the SPS and ZVS physics checks."""
    require(out.get("schema") == SCHEMA and out["foil"] == source["foil"],
            f"expected foil sweep v2 with original settings, got {out.get('error', out.get('schema'))}")
    original = {k: v for k, v in source.items() if k != "foil"}
    projected = {k: v for k, v in out.items() if k not in ("foil", "rows")}
    projected["schema"] = dab.SCHEMA
    projected["rows"] = [{k: v for k, v in row.items() if k != "foil"} for row in out["rows"]]
    require(projected == baseline, "enabling foil changed the static SPS or ZVS result")
    close(out["series_uh"], out["leakage_uh"], "default series inductance")
    close(out["resistance_mohm"], 0., "default external resistance")

    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.reader(stream, strict=True)
        require(tuple(next(reader, ())) == COLUMNS, "incorrect v2 CSV header")
        records = list(reader)
    require(len(records) == len(out["rows"]), "missing or extra CSV rows")
    buf = io.StringIO(newline="")
    writer = csv.writer(buf)
    writer.writerow(dab.COLUMNS)
    counts = Counter()
    for line, (cells, row) in enumerate(zip(records, out["rows"]), 2):
        label = f"CSV line {line}"
        require(len(cells) == len(COLUMNS) and cells[0] == SCHEMA, label + " invalid schema or width")
        writer.writerow([dab.SCHEMA, *cells[1:len(dab.COLUMNS)]])
        temp, order, status, *values, flag = cells[len(dab.COLUMNS):]
        close(float(temp), source["foil"]["temperature_c"], label + " temperature")
        require(order == str(source["foil"]["max_order"]), label + " wrong order")
        counts[status] += 1
        point = row.get("foil")
        if point is None:
            require(status == "UNREACHABLE" and not any(values) and not flag,
                    label + " unreachable AC target needs blank result cells")
            continue
        expected = "BAND_PEAK_LIMIT" if point["peak_a"] > out["peak_limit_a"] else "BAND_LIMITED"
        require(status == expected, label + " wrong foil status")
        for key, cell in zip(FIELDS, values):
            close(float(cell), point[key], label + " foil_" + key)
        require(flag == str(point["peak_limit_sensitive"]).lower(), label + " wrong sensitivity")
    dab.check_csv(original, baseline, buf.getvalue().encode())
    return counts


def single(engine, source, out, row):
    """The AC input carries external L and R separately from the foil impedances."""
    window = deepcopy(source["circuit"]["window"])
    window["dab"].update(vin_v=row["vin_v"], vout_v=row["vout_v"],
                         frequency_hz=row["frequency_khz"] * 1000, target_w=row["demand"] * 1000,
                         external_uh=out["series_uh"] - out["leakage_uh"],
                         resistance_mohm=out["resistance_mohm"])
    case = dict(schema="wl.ac-foil.v1", window=window, settings=source["foil"])
    result = run(engine, case)
    point = row.get("foil")
    if point is None:
        require(set(result) == {"error"} and "无法达到目标功率" in result["error"],
                "expected single-point AC rejection despite a solved static point")
        return None
    require("error" not in result, f"single-point solve failed: {result.get('error')}")
    # This also checks field integrals and samples the resulting time waveform.
    ac.verify("single", case, result)
    p = result["coupled"]
    for key in FIELDS:
        close(point[key], result["loss_w"] if key == "copper_w" else p[key], "single " + key)
    limit = out["peak_limit_a"]
    sensitive = any((b["point"]["peak_a"] > limit) != (p["peak_a"] > limit)
                    for b in p["lower_bands"] if b["point"] is not None)
    require(point["peak_limit_sensitive"] is sensitive, "single-point peak comparison differs")
    return [(h["order"], complex(h["rac_mohm"] * 1e-3,
                                 math.tau * h["frequency_hz"] * h["leakage_uh"] * 1e-6))
            for h in result["harmonics"]]


def band(branches, vin, v2, target, limit):
    """Find the first crossing and bound the peak without using engine root or peak routines."""
    terms = [(n, z, 2 * math.sqrt(2) / (math.pi * n)) for n, z in branches]

    def power(phi):
        return sum((a*a * v2 * (vin * cmath.exp(1j*n*phi) - v2) / z).real
                   for n, z, a in terms)

    # Sample a quarter-cycle. A twice differentiable function differs from its
    # linear interpolant by at most max|f''| * step² / 8, including at interior maxima.
    step = math.pi / 2048
    highest = power(0.)
    require(highest < target, "default power sweep must start below target")
    for k in range(1, 1025):
        hi = k * step
        value = power(hi)
        if value >= target:
            break
        highest = max(highest, value)
    else:
        curvature = sum(n*n * a*a * v2 * vin / abs(z) for n, z, a in terms)
        require(highest + curvature * step**2 / 8 < target, "ambiguous reachability")
        return None
    lo = hi - step
    for _ in range(48):
        mid = (lo + hi) / 2
        if power(mid) < target:
            lo = mid
        else:
            hi = mid
    currents = [(n, a * (vin - v2 * cmath.exp(-1j*n*hi)) / z, z.real, a) for n, z, a in terms]
    # Absolute current repeats after pi. Both limits must agree on the peak verdict.
    peak = max(abs(math.sqrt(2) * sum((i * cmath.exp(1j*n*k*step)).imag
                                     for n, i, _, _ in currents)) for k in range(2048))
    error = math.sqrt(2) * sum(n*n * abs(i) for n, i, _, _ in currents) * step**2 / 8
    require(peak > limit or peak + error <= limit, "ambiguous peak limit")
    return dict(phase_deg=math.degrees(hi), peak_a=peak, error_a=error,
                rms_a=math.sqrt(sum(abs(i)**2 for _, i, _, _ in currents)),
                copper_w=sum(r * abs(i)**2 for _, i, r, _ in currents),
                pin_w=sum(a * vin * i.real for _, i, _, a in currents), pout_w=target,
                external_w=0., balance_w=0.)


def check_grid(out, impedances):
    limit = out["peak_limit_a"]
    warnings = 0
    for line, row in enumerate(out["rows"], 2):
        label = f"CSV line {line}"
        branches = impedances[row["frequency_khz"]]
        args = row["vin_v"], out["ratio"] * row["vout_v"], 1000 * row["demand"], limit
        expected = band(branches, *args)
        p = row.get("foil")
        require((expected is None) == (p is None), label + " incorrect foil reachability")
        if expected is None:
            continue
        for key in FIELDS:
            if key == "peak_a":
                require(expected[key] - 1e-8 <= p[key] <= expected[key] + expected["error_a"] + 1e-8,
                        label + " peak outside sampled bounds")
            else:
                close(p[key], expected[key], label + " " + key, rel=1e-8)
        lower = [band(branches[:i], *args) for i in range(1, len(branches))]
        sensitive = any((q["peak_a"] > limit) != (expected["peak_a"] > limit)
                        for q in lower if q is not None)
        require(p["peak_limit_sensitive"] is sensitive, label + " incorrect cutoff sensitivity")
        warnings += sensitive
    return warnings


def verify(folder, engine):
    source = json.loads((folder / "foil-sweep.json").read_bytes())
    axes = ([640, 720, 800, 880, 960], [288, 320, 352], [45, 50, 55], [25, 50, 75, 100, 125, 150])
    require(tuple(source[k] for k in dab.AXES) == axes and not source["circuit"]["graph"]["manual_phase"],
            "expected the default 5 × 3 × 3 × 6 target-power grid")
    settings = source["foil"]
    require(settings["coupled"] and settings["dab"] and settings["max_order"] == 5,
            "expected H5 foil feedback")
    out = run(engine, source)
    baseline = run(engine, {k: v for k, v in source.items() if k != "foil"})
    counts = check_csv(source, out, baseline, folder / "foil-sweep.csv")
    rows = {tuple(r[k] for k in dab.AXES): r for r in out["rows"]}
    impedances = {}
    for key in [(640, 288, 45, 25), (800, 320, 50, 100), (960, 352, 55, 100)]:
        require(rows[key].get("foil") is not None, f"expected solved witness {key}")
        impedances[key[2]] = single(engine, source, out, rows[key])
    rejected = next((r for r in rows.values()
                     if r.get("foil") is None and r["status"] != "NO_PHASE_BRACKET"), None)
    require(rejected is not None, "missing a static solution with unreachable AC target")
    single(engine, source, out, rejected)
    warnings = check_grid(out, impedances)
    require(warnings > 0, "expected a cutoff-sensitive peak verdict")
    print(f"Checked {len(rows)} rows, unchanged SPS/ZVS, four AC replays and H1/H3/H5 cutoffs.")
    print(f"Foil verdicts: {dict(counts)}. Peak-limit sensitivity: {warnings}.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="desktop walkthrough directory")
    parser.add_argument("--engine", type=Path, default=ENGINE, help="path to wl-engine")
    args = parser.parse_args()
    if not args.engine.is_file():
        parser.error("build with cargo build --locked -p wl-studio --bin wl-engine")
    try:
        verify(args.folder, args.engine.resolve())
    except (OSError, subprocess.SubprocessError, ValueError, TypeError, ArithmeticError,
            KeyError, csv.Error) as exc:
        parser.exit(1, f"Foil sweep check failed: {exc}\n")
