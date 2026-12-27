"""Replay a DAB sweep and check every result against periodic square-wave solutions."""
import argparse
from collections import Counter
from copy import deepcopy
import csv
from decimal import Decimal, localcontext
import hashlib
import io
from itertools import product
import json
import math
from pathlib import Path
import subprocess
import sys
import zipfile

sys.dont_write_bytecode = True
from check_circuit import ENGINE, close, require


AXES = ("vin_v", "vout_v", "frequency_khz", "demand")
FIXED = ("ratio", "leakage_uh", "series_uh", "resistance_mohm", "peak_limit_a")
SOLVED = ("phase_deg", "peak_a", "rms_a", "pout_w", "pin_w")
LEGACY_COLUMNS = ("schema", "source", "mode", *AXES[:3], "target_kw", "requested_phase_deg",
                  *FIXED, "status", "phase_deg", "peak_a", "margin_a", "rms_a", "pout_w", "pin_w",
                  "p90_w")
CHARGE_FIELDS = ("primary_pf", "secondary_pf", "dead_ns")
ZVS_FIELDS = ("primary_a", "secondary_a", "primary_min_a", "secondary_min_a",
              "primary_ok", "secondary_ok", "overlap")
COLUMNS = (*LEGACY_COLUMNS, *CHARGE_FIELDS, *("zvs_" + k for k in ZVS_FIELDS))
SCHEMA = "wl.dab-sweep-results.v1"


def independent_point(result, row, phase):
    """Superpose the two bridge responses. Time is in units of one half-period."""
    with localcontext() as ctx:
        values = (row["vin_v"], row["vout_v"], result["ratio"], row["frequency_khz"],
                  result["series_uh"], result["resistance_mohm"], phase)
        v1, v2, n, khz, uh, mohm, degrees = (Decimal(str(value)) for value in values)
        v2 *= n
        r = mohm / 1000
        # For small R the power balance loses digits twice, first in the
        # individual bridge integrals and again in the difference Pin − Pout.
        ctx.prec = 48 + (max(0, -(500 * r / khz / uh).adjusted()) * 3 if r else 0)
        h_over_l = 500 / (khz * uh)
        x = r * h_over_l
        denom = 1 + (-x).exp()

        def response(t):
            # Unit voltage, positive on [0, 1). Return i(t) and the signed
            # integral over [t, t+1]. Both functions are half-wave antisymmetric.
            if t < 0:
                current, area = response(t + 1)
                return -current, -area
            if not r:
                return h_over_l * (t - Decimal("0.5")), h_over_l * t * (1 - t)
            current = (1 - 2 * (-x * t).exp() / denom) / r
            return current, (1 - 2 * t) / r + 2 * current / x

        d = degrees / 180
        q0, a0 = response(Decimal(0))
        qp, ap = response(d)
        qm, am = response(-d)
        i, j = v1 * q0 - v2 * qm, v1 * qp - v2 * q0
        pin = v1 * (v1 * a0 - v2 * am)
        pout = v2 * (v1 * ap - v2 * a0)
        # Current extrema occur at bridge edges. In the lossless case use
        # the exact integral of the squared ramps instead of dividing by R.
        i2 = (pin - pout) / r if r else (i*i + j*j + (2*abs(d) - 1)*i*j) / 3
        # j is evaluated at the secondary rising edge t=d, including d<0,
        # rather than the falling edge at t=1+d. Convert it to secondary amps.
        return dict(peak_a=float(max(abs(i), abs(j))), rms_a=float(i2.sqrt()),
                    pin_w=float(pin), pout_w=float(pout), primary_a=float(-i), secondary_a=float(n*j))


def check_zvs(out, row, reference, label):
    zvs = row["zvs"]
    require(isinstance(zvs, dict) and set(zvs) == set(ZVS_FIELDS), label + " invalid ZVS fields")
    charge = out.get("charge")
    for side, v, ratio in (("primary", row["vin_v"], 1), ("secondary", row["vout_v"], out["ratio"])):
        # Two devices must exchange charge at each bridge-leg transition.
        minimum = 2e-3 * charge[side + "_pf"] * v / charge["dead_ns"] if charge else 0.
        current = reference[side + "_a"]
        close(zvs[side + "_a"], current, label + " " + side + " edge current", rel=1e-8)
        close(zvs[side + "_min_a"], minimum, label + " " + side + " required current")
        tolerance = 64 * sys.float_info.epsilon * max(1., ratio * reference["peak_a"])
        ok = current > tolerance and current + tolerance >= minimum
        require(zvs[side + "_ok"] is ok, label + " incorrect " + side + " switching verdict")
    separation_s = abs(row["phase_deg"]) / (360 * (row["frequency_khz"] * 1000))
    overlap = charge is not None and separation_s < charge["dead_ns"] / 1e9
    require(zvs["overlap"] is overlap, label + " incorrect dead-time overlap flag")


def zvs_pass(row):
    z = row["zvs"]
    return z is not None and z["primary_ok"] and z["secondary_ok"] and not z["overlap"]


def joint_verdict(row):
    if row["status"] == "PEAK_LIMIT":
        return "REJECT"
    if row["zvs"] is None or row["zvs"]["overlap"]:
        return "REVIEW"
    return "PASS" if zvs_pass(row) else "REJECT"


def screening_counts(rows):
    solved = [r["zvs"] for r in rows if r["zvs"] is not None]
    verdicts = Counter(map(joint_verdict, rows))
    return dict(zvs_evaluated=len(solved),
                zvs_primary_ok=sum(z["primary_ok"] for z in solved),
                zvs_secondary_ok=sum(z["secondary_ok"] for z in solved),
                zvs_overlap=sum(z["overlap"] for z in solved),
                zvs_both_no_overlap=sum(zvs_pass(r) for r in rows),
                joint_pass=verdicts["PASS"], joint_reject=verdicts["REJECT"],
                joint_review=verdicts["REVIEW"])


def check_physics(out, row, label):
    p90 = independent_point(out, row, 90)["pout_w"]
    close(row["p90_w"], p90, label + " Pout at +90°", rel=1e-8)
    if row["status"] == "NO_PHASE_BRACKET":
        require(not out["manual_phase"], label + " manual phase cannot be unbracketed")
        require(all(row[k] is None for k in SOLVED), label + " unexpected solution fields")
        require(row.get("zvs") is None, label + " unexpected ZVS estimate without a solution")
        p0 = independent_point(out, row, 0)["pout_w"]
        target = 1000 * row["demand"]
        require(target < p0 or target > p90, label + " target is bracketed by 0° and 90°")
        return
    require(row["status"] == ("PEAK_LIMIT" if row["peak_a"] > out["peak_limit_a"] else "PASS"),
            label + " incorrect peak verdict")
    if out["manual_phase"]:
        close(row["phase_deg"], row["demand"], label + " requested phase")
    else:
        require(0 <= row["phase_deg"] <= 90, label + " phase outside target solver range")
        close(row["pout_w"], row["demand"] * 1000, label + " requested output power")
    expected = independent_point(out, row, row["phase_deg"])
    if "zvs" in row:
        check_zvs(out, row, expected, label)
    for key in ("peak_a", "rms_a", "pin_w", "pout_w"):
        value = expected[key]
        require(math.isclose(row[key], value, rel_tol=1e-8, abs_tol=1e-7),
                f"{label} independent {key} expected {value}, got {row[key]}")


def check_csv(source, out, raw_csv):
    require(source["schema"] == "wl.dab-sweep.v1" and source["circuit"]["schema"] == "wl.circuit.v1",
            "unexpected input schema")
    require(out["schema"] == SCHEMA and out["source"] == "simulation", "unexpected result metadata")
    manual = source["circuit"]["graph"]["manual_phase"]
    require(out["manual_phase"] is manual, "control mode changed")
    window = source["circuit"]["window"]
    close(out["peak_limit_a"], window["dab"]["peak_limit_a"], "peak limit")
    turns = [layer["turns"] for layer in window["layers"]]
    close(out["ratio"], sum(t for t in turns if t > 0) / -sum(t for t in turns if t < 0),
          "turns ratio")
    require(out["series_uh"] >= out["leakage_uh"] > 0 and out["resistance_mohm"] >= 0,
            "invalid series impedance")
    reader = csv.reader(io.StringIO(raw_csv.decode("utf-8-sig")), strict=True)
    columns = tuple(next(reader, []))
    charge = source.get("charge")
    require(out.get("charge") == charge, "charge parameters differ from input")
    if charge is not None:
        require(set(charge) == set(CHARGE_FIELDS)
                and all(type(v) in (int, float) and math.isfinite(v) and v > 0 for v in charge.values()),
                "invalid charge parameters")
    require(columns == COLUMNS or (charge is None and columns == LEGACY_COLUMNS),
            "unexpected CSV columns or order")
    if columns == COLUMNS or any("zvs" in row for row in out["rows"]):
        require(all("zvs" in row for row in out["rows"]), "engine output missing ZVS fields")
    records = list(reader)
    axes = [source[k] for k in AXES]
    require(all(len(values) == len(set(values)) for values in axes), "duplicate axis value")
    require(0 < len(records) == len(out["rows"]) == math.prod(map(len, axes)),
            "incomplete or duplicated sweep")
    for line, (coords, row, cells) in enumerate(zip(product(*axes), out["rows"], records), 2):
        label = f"row {line}"
        require(len(cells) == len(columns), label + " wrong column count")
        for key, expected in zip(AXES, coords):
            close(row[key], expected, label + " " + key)
        check_physics(out, row, label)
        expected = {**row, **{k: out[k] for k in FIXED},
                    "schema": SCHEMA, "source": "simulation", "mode": "PHASE" if manual else "POWER",
                    "target_kw": None if manual else row["demand"],
                    "requested_phase_deg": row["demand"] if manual else None,
                    "margin_a": None if row["peak_a"] is None else out["peak_limit_a"] - row["peak_a"]}
        expected.update(charge or {})
        expected.update(("zvs_" + k, v) for k, v in (row.get("zvs") or {}).items())
        for key, cell in zip(columns, cells):
            value = expected.get(key)
            if isinstance(value, bool):
                value = str(value).lower()
            if value is None or isinstance(value, str):
                require(cell == (value or ""), f"{label} {key} expected {value!r}, got {cell!r}")
            else:
                try:
                    number = float(cell)
                except ValueError as err:
                    raise ValueError(f"{label} {key} invalid number {cell!r}") from err
                close(number, value, label + " " + key)


def check_single_points(engine, source, out):
    """Replay the original schematic at endpoints and a witness for each verdict and sign."""
    rows = out["rows"]
    witnesses = {}
    for index, row in enumerate(rows):
        phase = row.get("phase_deg")
        sign = None if phase is None else (phase > 0) - (phase < 0)
        witnesses.setdefault((row["status"], sign), index)
    sample = sorted({0, len(rows)//2, len(rows)-1, *witnesses.values()})
    case = deepcopy(source["circuit"])
    for index in sample:
        row = rows[index]
        op = case["window"]["dab"]
        op.update(vin_v=row["vin_v"], vout_v=row["vout_v"], frequency_hz=1000*row["frequency_khz"])
        if out["manual_phase"]:
            case["graph"]["phase_deg"] = row["demand"]
        else:
            op["target_w"] = 1000*row["demand"]
        point = json.loads(subprocess.check_output([engine], input=json.dumps(case).encode(), timeout=60))
        label = f"single-point replay {index}"
        if row["status"] == "NO_PHASE_BRACKET":
            require("未夹根" in point.get("error", ""), label + " expected no phase bracket")
            continue
        require(point.get("schema") == "wl.circuit-results.v1" and point["source"] == "simulation"
                and point["mode"] == "DAB" and point["status"] == row["status"],
                f"{label} {point.get('error', 'status mismatch')}")
        for key in FIXED[:-1] + SOLVED:
            close(point[key], out[key] if key in FIXED else row[key], label + " " + key)
    return sample


def verify(folder, engine, bundle):
    files = {name: (folder / name).read_bytes() for name in ("dab-sweep.json", "dab-sweep.csv")}
    source = json.loads(files["dab-sweep.json"])
    raw = subprocess.check_output([engine], input=files["dab-sweep.json"], timeout=60)
    out = json.loads(raw)
    require("error" not in out, f"wl-engine failed: {out.get('error')}")
    check_csv(source, out, files["dab-sweep.csv"])
    sample = check_single_points(engine, source, out)
    counts = Counter(row["status"] for row in out["rows"])
    print(f"Verified {len(out['rows'])} rows against CSV and independent DAB solutions, "
          f"{len(sample)} single-point replays. {dict(counts)}")
    screening = screening_counts(out["rows"]) if "zvs" in out["rows"][0] else None
    if screening:
        print(f"ZVS screening ({'charge' if out.get('charge') else 'polarity'}): {screening}")
    if not bundle:
        return
    files["dab-sweep-results.json"] = raw
    manifest = dict(
        schema="wl.dab-sweep-bundle.v1", source="simulation", rows=len(out["rows"]),
        mode="PHASE" if out["manual_phase"] else "POWER", verdicts=counts,
        axes=AXES, demand_unit="deg" if out["manual_phase"] else "kW",
        peak_limit_a=out["peak_limit_a"], ratio=out["ratio"],
        leakage_uh=out["leakage_uh"], series_uh=out["series_uh"],
        resistance_mohm=out["resistance_mohm"],
        single_point_replay_indices_zero_based=sample,
        sha256={name: hashlib.sha256(data).hexdigest() for name, data in files.items()},
        notes=[
            "所有行共用同一原理图和静磁场漏感。划分训练与验证数据时建议按绕组结构和原理图分组。",
            "输入 JSON 可通过标准输入送入 wl-engine。CSV 中无解或不适用的数值字段留空。",
            "PASS 只通过原边峰值筛选。NO_PHASE_BRACKET 表示 0° 到 90° 两端未夹住目标功率。",
            "p90_w 是 +90° 的输出功率。负移相允许反向传输。串联参数、峰值和有效值均折算到原边。",
            "稳态单移相仿真未计入开关损耗、磁芯损耗、温升或交流铜损反馈。"
        ])
    if screening:
        manifest.update(screening=screening, charge=out.get("charge"))
        manifest["notes"].extend([
            "ZVS 数据见复算结果 JSON。换流电流按各侧实际安培数给出，正号有利于该侧换流。无电荷参数时仅判极性。",
            "两侧 ok 分别判断。joint_pass 要求峰值通过、两侧换流判据通过且无死区重叠，不能确认硬件软开关。",
            "峰值超限时直接排除。未夹根或峰值合格但死区重叠时归入 joint_review。"
        ])
    files["manifest.json"] = (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode()
    path = folder / "WattLattice-dab-sweep-data.zip"
    with zipfile.ZipFile(path, "w") as archive:
        for name, data in files.items():
            archive.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)
    print(path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--bundle", action="store_true", help="also write a verified dataset ZIP")
    args = parser.parse_args()
    if not args.engine.is_file():
        parser.error("build wl-engine with cargo build --release --locked -p wl-studio --bin wl-engine")
    verify(args.folder, args.engine.resolve(), args.bundle)
