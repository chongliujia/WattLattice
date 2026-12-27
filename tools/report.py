"""Render the four checked-in study inputs as one portable offline report (stdlib only)."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "fixtures"


def read_run(directory, case):
    manifest = json.loads((directory / "manifest.json").read_text())
    for name in ["input.json"] + (["sweep.csv"] if case.startswith("dab/") else
                                  ["sections.csv", "designs.csv", "waveforms.csv", "field.csv"]):
        if hashlib.sha256((directory / name).read_bytes()).hexdigest() != manifest["sha256"][name]:
            raise ValueError(f"run checksum mismatch: {directory / name}")
    config = json.loads((directory / "input.json").read_text())
    if config != json.loads((FIXTURES / case).read_text()):
        raise ValueError(f"{directory} must be generated from {case}")
    return config


def rows(path):
    with path.open(encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            yield {k: (v if k in {"status", "section", "case_id"} else float(v) if v else None)
                   for k, v in row.items()}


def data(root):
    design = root / "design"
    config = read_run(design, "mft/v1/design.json")
    designs = list(rows(design / "designs.csv"))
    for d in designs:
        d.update(trace=[], gap=config["layers"][1]["gap_before_mm"] + d["offset_mm"], field=[])
    for r in rows(design / "waveforms.csv"):
        designs[int(r["design_id"])]["trace"].append([r["time_s"]*1e6, r["primary_a"]])
    # The design fixture has one uniform 0.5 mm grid. Show cell RMS of |B|, in µT.
    for r in rows(design / "field.csv"):
        if not all(math.isclose(r[f"{a}1_m"] - r[f"{a}0_m"], 0.0005) for a in "xy"):
            raise ValueError("design heat map expects a uniform mesh")
        b2 = sum(r[k]**2 for k in ("bx_se_t", "by_se_t", "bx_nw_t", "by_nw_t"))
        designs[int(r["design_id"])]["field"].append(round(math.sqrt(b2/2)*1e6, 2))
    if not all(len(d["field"]) == 44*200 for d in designs):
        raise ValueError("unexpected grid dimensions")
    read_run(root / "dab", "dab/v1/case.json")
    grid = list(rows(root / "dab" / "sweep.csv"))
    ref = json.loads((FIXTURES / "mft/v1/reference.json").read_text())
    for key, case in (("ferrite", "ferrite"), ("nano", "nanocrystalline")):
        read_run(root / key, f"mft/v1/{case}.json")
        result, = rows(root / key / "designs.csv")
        ref[key].update(result, sections=list(rows(root / key / "sections.csv")))
    return {"designs": designs, "reference": ref, "sweep": grid}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="parent of design, ferrite, nano and dab run directories")
    args = parser.parse_args()
    payload = json.dumps(data(args.root), allow_nan=False, separators=(",", ":")).replace("<", r"\u003c")
    template = Path(__file__).with_name("report.html").read_text(encoding="utf-8")
    out = args.root / "report.html"
    out.write_text(template.replace("/*DATA*/", payload), encoding="utf-8")
    print(out)
