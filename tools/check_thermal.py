#!/usr/bin/env python3
"""Verify an electrothermal walkthrough using nodal heat balances and fixed-temperature FEM."""
import argparse
from copy import deepcopy
import csv
import json
import math
import os
from pathlib import Path
import subprocess

import check_coupled as ac
from check_coupled import close, require


ENGINE = ac.TARGET / "debug" / ("wl-engine.exe" if os.name == "nt" else "wl-engine")
COLUMNS = ("schema", "source", "iteration", "winding_c", "core_c", "winding_w", "dc_w",
           "core_w", "residual_c", "phase_deg", "rms_a", "peak_a")


def run(engine, case):
    return json.loads(subprocess.check_output([engine], input=ac.encode(case), timeout=180))


def core_loss(case, out):
    """Symmetric triangular flux, NETL N87 near-room-temperature fit, Eq. 5 / Table 5."""
    window = case["ac"]["window"]
    op = window["dab"]
    n = sum(max(0, layer["turns"]) for layer in window["layers"])
    hz = op["frequency_hz"]
    b_t = op["vin_v"] / (4 * n * hz * case["area_mm2"] * 1e-6)
    require(case["material"] == "N87" and 10000 <= hz <= 200000 and 0.015 <= b_t <= 0.060,
            "the walkthrough must stay inside the N87 loss domain")
    watts = case["mass_kg"] * 8.13979798102726e-6 * hz**1.72243554136948 * b_t**2.09754521642878
    close(out["peak_mt"], 1000 * b_t, "peak flux density")
    close(out["core_w"], watts, "reference core loss")
    return watts


def uniform_loss(source, step):
    """Sum I²R for each foil turn using trial conductivity and the primary RMS current."""
    w = source["window"]
    turns = [layer["turns"] for layer in w["layers"]]
    ratio = sum(n for n in turns if n > 0) / -sum(n for n in turns if n < 0)
    sigma = 58e6 / (1 + 0.00393 * (step["winding_c"] - 20))
    length_m = w["path_mm"][0] * 1e-3
    losses = []
    for layer in w["layers"]:
        n = abs(layer["turns"])
        area_m2 = layer["height_mm"] * layer["thickness_mm"] * source["settings"]["fill"] * 1e-6 / n
        amps = step["rms_a"] * (1 if layer["turns"] > 0 else ratio)
        losses.append(n * length_m * amps**2 / (sigma * area_m2))
    return math.fsum(losses)


def check_network(case, out):
    """Solve the 2x2 thermal conductance system independently at each trial loss."""
    s, steps = case["settings"], out["steps"]
    require(out["settings"] == s and len(steps) >= 2, "wrong settings or missing iterations")
    ambient = s["ambient_c"]
    gw, gc, gx = (1000 / s[k] for k in
                  ("winding_ambient_mk_w", "core_ambient_mk_w", "winding_core_mk_w"))
    require(min(gw, gc, gx) > 0, "expected positive thermal conductances")
    det = (gw + gx) * (gc + gx) - gx**2
    pc = core_loss(case, out)
    close(steps[0]["winding_c"], ambient, "cold start")
    for number, row in enumerate(steps, 1):
        tw, tc, pw = row["winding_c"], row["core_c"], row["winding_w"]
        require(ambient <= tw <= 180 and pw > 0, f"invalid trial {number}")
        close(row["dc_w"], uniform_loss(case["ac"], row), f"trial {number} uniform copper loss")
        # At trial Tw the core already balances its own load and winding exchange.
        qwa, qca, qwc = gw * (tw - ambient), gc * (tc - ambient), gx * (tw - tc)
        close(qca - qwc, pc, f"trial {number} core heat balance")
        target = ambient + ((gc + gx) * pw + gx * pc) / det
        close(row["residual_c"], target - tw, f"trial {number} winding residual")
        balance = math.fsum((pw, pc, -qwa, -qca))
        converged = abs(target - tw) <= 1e-5 and abs(balance) <= 1e-7 * max(1, pw + pc)
        require(converged == (number == len(steps)), f"bad termination at trial {number}")

    for key in ("winding_c", "core_c", "winding_w"):
        close(out[key], steps[-1][key], "final " + key)
    for key, value in (("winding_to_air_w", qwa), ("core_to_air_w", qca),
                       ("winding_to_core_w", qwc), ("balance_w", balance)):
        close(out[key], value, key)
    close(pw - qwa - qwc, out["balance_w"], "winding heat balance")


def check_steps(path, out):
    with path.open(encoding="utf-8-sig", newline="") as file:
        reader = csv.reader(file, strict=True)
        require(tuple(next(reader, ())) == COLUMNS, "wrong iteration CSV header")
        rows = list(reader)
    require(len(rows) == len(out["steps"]), "missing or extra iteration records")
    for i, (record, step) in enumerate(zip(rows, out["steps"]), 1):
        require(len(record) == len(COLUMNS) and record[:3] ==
                ["wl.thermal-iterations.v1", "simulation", str(i)], f"wrong trial {i} metadata")
        for key, cell in zip(COLUMNS[3:], record[3:]):
            expected = out[key] if key == "core_w" else step[key]
            close(float(cell), expected, f"trial {i} CSV {key}", rtol=1e-10)


def check_losses(path, out):
    with path.open(encoding="utf-8-sig", newline="") as file:
        reader = csv.DictReader(file, strict=True)
        names = reader.fieldnames or []
        require(len(names) == len(set(names)) == 34, "wrong thermal loss CSV width")
        rows = list(reader)
    field, point = out["ac"], out["ac"]["coupled"]
    harmonics = field["harmonics"]
    sensitive = any((band["point"]["peak_a"] > point["peak_limit_a"]) !=
                    (point["peak_a"] > point["peak_limit_a"])
                    for band in point["lower_bands"] if band["point"] is not None)
    require(len(rows) == len(harmonics), "unexpected number of thermal loss rows")
    for row, harmonic, (re, im) in zip(rows, harmonics, point["currents_a"], strict=True):
        require(None not in row and row["schema"] == "wl.ac-loss.v3" and row["source"] == "simulation"
                and row["order"] == str(harmonic["order"]), "wrong thermal loss CSV metadata")
        require(row["excitation_status"] == field["excitation_status"] and
                row["peak_limit_sensitive"] == str(sensitive).lower(), "wrong peak classification")
        for key in ("winding_c", "core_c", "core_w"):
            close(float(row[key]), out[key], "loss CSV " + key)
        for key in ("frequency_hz", "skin_mm", "rac_mohm", "rdc_mohm", "leakage_uh",
                    "loss_w", "dc_w", "coarse_w", "balance_error", "current_error"):
            close(float(row[key]), harmonic[key], "loss CSV " + key)
        for key in ("phase_deg", "target_w", "peak_limit_a", "external_uh", "resistance_mohm"):
            close(float(row[key]), point[key], "loss CSV " + key)
        for key in ("pin_w", "pout_w", "external_w", "rms_a", "peak_a", "balance_w"):
            close(float(row["band_" + key]), point[key], "loss CSV " + key)
        close(float(row["ambient_c"]), out["settings"]["ambient_c"], "ambient temperature")
        close(float(row["band_copper_w"]), out["winding_w"], "total winding loss")
        close(float(row["primary_rms_a"]), harmonic["rms_a"], "harmonic current")
        close(complex(float(row["primary_re_a"]), float(row["primary_im_a"])), complex(re, im),
              "harmonic phasor")


def replay(engine, source, step, embedded=None):
    case = deepcopy(source)
    case["settings"]["temperature_c"] = step["winding_c"]
    fixed = run(engine, case)
    require("error" not in fixed, f"fixed-temperature replay failed: {fixed.get('error')}")
    # Integrate the Q1 current, magnetic energy and losses, and independently
    # integrate the reconstructed waveform against both bridge voltages.
    ac.verify("replay", case, fixed)
    close(step["winding_w"], fixed["loss_w"], "replayed copper loss")
    close(step["dc_w"], fixed["dc_w"], "replayed uniform copper loss")
    for key in ("phase_deg", "rms_a", "peak_a"):
        close(step[key], fixed["coupled"][key], "replayed " + key)
    if embedded is not None:
        require(fixed == embedded, "embedded hot field differs from the final AC replay")


def check_rejections(engine, source):
    for label, section, key, value, reason in [
        ("missing iron-loss model", None, "material", "N97", "N87"),
        ("out-of-domain flux", None, "area_mm2", 500, "60 mT"),
        ("zero thermal resistance", "settings", "winding_core_mk_w", 0, "热阻"),
        ("insufficient cooling", "settings", "winding_ambient_mk_w", 40, "180"),
    ]:
        case = deepcopy(source)
        (case[section] if section else case)[key] = value
        result = run(engine, case)
        require(set(result) == {"error"} and reason in result["error"],
                f"expected rejection for {label}, got {result.get('error', 'partial results')}")


def verify(folder, engine):
    source = json.loads((folder / "thermal-input.json").read_bytes())
    require(source["schema"] == "wl.electrothermal.v1" and source["ac"]["settings"]["coupled"],
            "expected a coupled electrothermal input")
    out = run(engine, source)
    require(out.get("schema") == "wl.electrothermal-results.v1" and out["source"] == "simulation",
            f"unexpected thermal response: {out.get('error', out.get('schema'))}")
    check_network(source, out)
    check_steps(folder / "thermal-steps.csv", out)
    check_losses(folder / "thermal-loss.csv", out)
    replay(engine, source["ac"], out["steps"][0])
    replay(engine, source["ac"], out["steps"][-1], out["ac"])
    check_rejections(engine, source)
    print(f"{len(out['steps'])} thermal iterations, cold and final AC replays, four rejections.")
    print(f"Winding {out['winding_c']:.5f} C, core {out['core_c']:.5f} C, "
          f"copper {out['winding_w']:.4f} W, iron {out['core_w']:.4f} W, "
          f"heat imbalance {out['balance_w']:.3g} W.")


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
        parser.exit(1, f"Thermal check failed: {exc}\n")
