#!/usr/bin/env python3
"""Verify turn-resolved AC, DAB and heat feedback and optional desktop exports."""
import argparse
from copy import deepcopy
import csv
import json
import math
from pathlib import Path
import subprocess

import check_coupled as ac
from check_coupled import close, require
import check_heat
from check_thermal import ENGINE, run


FIXTURE = ac.ROOT / "fixtures/ac/turn-feedback.json"
METRICS = ("peak_c", "loss_w", "dc_w", "rms_a", "phase_deg", "peak_a", "field_change_k")


def sigma(c):
    return 58e6 / (1 + 0.00393 * (c - 20))


def compare(values, expected, label):
    for i, (actual, target) in enumerate(zip(values, expected, strict=True), 1):
        close(actual, target, f"{label} turn {i}", rtol=1e-10)


def verify_solution(case, out, step, conductivities=None):
    """Reintegrate the full electrical and thermal fields at each endpoint."""
    heat = out["heat"]
    require(heat["settings"] == case["heat"]["settings"]
            and heat["ambient_c"] == case["heat"]["ambient_c"], "wrong cooling inputs")
    ac.verify("turns", case, out, turn_sigma=conductivities)
    check_heat.verify(heat, out)
    for key in ("turn_mean_c", "turn_loss_w"):
        compare(step[key], heat[key], key)
    close(step["peak_c"], heat["peak_c"], "hot spot")
    for key in ("loss_w", "dc_w"):
        close(step[key], out[key], key)
    for key in ("phase_deg", "rms_a", "peak_a"):
        close(step[key], out["coupled"][key], "DAB " + key)
    for h in out["harmonics"]:
        if conductivities is None:
            require("turn_skin_mm" not in h, "unexpected per-turn data in v2")
            continue
        # Skin depth in nonmagnetic copper, using the actual electrical inputs.
        depths = [1e3 / math.sqrt(math.pi * h["frequency_hz"] * 4e-7 * math.pi * s)
                  for s in conductivities]
        compare(h["turn_skin_mm"], depths, f"H{h['order']} skin depth")
        close(h["skin_mm"], min(depths), "minimum skin depth")


def verify_steps(case, report, ratio):
    """Reconstruct each electrical trial from the previous thermal response."""
    ambient = case["heat"]["ambient_c"]
    steps = report["steps"]
    n = sum(abs(layer["turns"]) for layer in case["window"]["layers"])
    require(2 <= len(steps) <= 32 and report["tolerance_k"] == 0.001, "wrong stopping criteria")
    trial = last_means = [ambient] * n
    last_peak, weight, previous = ambient, 0.8, []
    for number, row in enumerate(steps, 1):
        trial_c, mean, losses = row["turn_temperature_c"], row["turn_mean_c"], row["turn_loss_w"]
        label = f"iteration {number}"
        compare(trial_c, trial, label + " input")
        require(all(ambient <= t <= 180 for t in trial_c) and len(mean) == n
                and all(ambient <= m <= row["peak_c"] for m in mean), label + " temperatures")
        require(0 < row["rms_a"] <= row["peak_a"] and 0 < row["phase_deg"] <= 90,
                label + " invalid DAB point")
        dc = [r * 1e-3 * row["rms_a"]**2 for r in ac.turn_dc_mohm(case, map(sigma, trial_c), ratio)]
        close(row["dc_w"], math.fsum(dc), label + " uniform loss")
        close(row["loss_w"], math.fsum(losses), label + " total copper loss")
        for uniform, loss in zip(dc, losses, strict=True):
            require(loss >= uniform - 1e-8, label + " loss below uniform-current bound")

        residual = [m - t for m, t in zip(mean, trial_c)]
        error = max(map(abs, residual))
        close(row["residual_k"], error, label + " maximum turn residual", atol=1e-10)
        # Intermediate nodal fields are not exported. Every area average and the
        # maximum temperature are bounded by the largest nodal change.
        change = row["field_change_k"]
        lower = max(abs(row["peak_c"] - last_peak), max(abs(m - p) for m, p in zip(mean, last_means)))
        require(math.isfinite(change) and change >= 0 and change + 1e-8 >= lower,
                label + " inconsistent field change")
        require((error <= 0.001 and change <= 0.001) == (number == len(steps)),
                label + " incorrect termination")
        # Bounded Aitken relaxation on the entire residual vector.
        delta = [r - old for r, old in zip(residual, previous)]
        norm2 = math.fsum(d*d for d in delta)
        dot = math.fsum(p*d for p, d in zip(previous, delta))
        weight = 0.8 if norm2 <= 1e-20 else min(1.25, max(0.2, -weight * dot / norm2))
        trial = [min(180, max(ambient, t + weight*r)) for t, r in zip(trial_c, residual)]
        previous, last_means, last_peak = residual, mean, row["peak_c"]

    require(last_peak <= 180 and max(trial_c) > min(trial_c) > ambient, "invalid final temperatures")
    compare(report["turn_temperature_c"], trial_c, "final electrical inputs")
    conductivities = list(map(sigma, trial_c))
    compare(report["turn_conductivity_s_m"], conductivities, "conductivity")
    return conductivities


def verify_table(path, rows):
    with path.open(encoding="utf-8-sig", newline="") as file:
        reader = csv.DictReader(file, strict=True)
        require(reader.fieldnames == list(rows[0]), f"wrong {path.name} header")
        for number, (actual, expected) in enumerate(zip(reader, rows, strict=True), 2):
            require(None not in actual, f"extra cells in {path.name}")
            for key, value in expected.items():
                label = f"{path.name} line {number} {key}"
                if isinstance(value, str) or key in ("iteration", "turn", "winding_turn"):
                    require(actual[key] == str(value), label)
                else:
                    close(float(actual[key]), value, label, rtol=1e-10)


def verify_exports(folder, report, heat):
    require(json.loads((folder / "turn-report.json").read_bytes()) == report, "desktop trace differs")
    history, final = [], []
    for iteration, row in enumerate(report["steps"], 1):
        for i, t in enumerate(row["turn_temperature_c"]):
            m = row["turn_mean_c"][i]
            history.append(dict(schema="wl.turn-feedback.v1", source="simulation", iteration=iteration,
                                turn=i+1, ac_temperature_c=t, mean_c=m, conductivity_s_m=sigma(t),
                                residual_k=abs(t-m), **{key: row[key] for key in METRICS},
                                turn_loss_w=row["turn_loss_w"][i]))
    counts = [0, 0]
    for i, primary in enumerate(heat["primary"]):
        counts[primary] += 1
        t, m = report["turn_temperature_c"][i], heat["turn_mean_c"][i]
        final.append(dict(schema="wl.turn-temperatures.v2", source="simulation", turn=i+1,
                          winding="primary" if primary else "secondary", winding_turn=counts[primary],
                          loss_w=heat["turn_loss_w"][i], mean_c=m, peak_c=heat["turn_peak_c"][i],
                          ambient_c=heat["ambient_c"], **heat["settings"], ac_temperature_c=t,
                          conductivity_s_m=sigma(t), residual_k=abs(m-t)))
    verify_table(folder / "turn-feedback.csv", history)
    verify_table(folder / "turn-temperatures.csv", final)


def verify_errors(engine, case):
    def rejected(request, reason):
        result = run(engine, request)
        require(set(result) == {"error"} and reason in result["error"],
                f"expected rejection containing {reason}, got {result.get('error')}")

    bad = deepcopy(case)
    bad["settings"]["coupled"] = False
    rejected(bad, "DAB")
    conflict = json.loads(check_heat.SAMPLE.read_bytes())
    conflict["ac"] = case
    rejected(conflict, "双节点")
    bad = deepcopy(case)
    bad["heat"]["ambient_c"] = 180
    rejected(bad, "环境温度")
    hot = deepcopy(case)
    hot["settings"]["resolution"] = 2
    hot["heat"]["settings"]["h_w_m2k"] = 50
    rejected(hot, "180")


def check(engine, folder, coarse=False):
    case = json.loads(FIXTURE.read_bytes())
    if folder:
        require(json.loads((folder / "turn-input.json").read_bytes()) == case, "desktop input differs")
    verify_errors(engine, case)
    out = run(engine, case)
    require("error" not in out, out.get("error"))
    report, heat = out["feedback"], out["heat"]
    steps = report["steps"]
    conductivities = verify_steps(case, report, out["ratio"])
    verify_solution(case, out, steps[-1], conductivities)
    del out
    if folder:
        verify_exports(folder, report, heat)

    fixed = deepcopy(case)
    del fixed["heat"]["feedback"]
    ambient = fixed["settings"]["temperature_c"] = fixed["heat"]["ambient_c"]
    cold = run(engine, fixed)
    require("error" not in cold and "feedback" not in cold, cold.get("error", "unexpected feedback"))
    verify_solution(fixed, cold, steps[0])
    require(all(heat[key] == cold["heat"][key] for key in ("x_mm", "y_mm", "turn")),
            "thermal grid changed during feedback")
    initial = max(abs(t - ambient) for t in cold["heat"]["temperature_c"])
    close(steps[0]["field_change_k"], initial, "initial field change")
    del cold
    if coarse:
        other = deepcopy(case)
        other["settings"]["resolution"] = 2
        trial = run(engine, other)
        require("error" not in trial, trial.get("error"))
        sigmas = verify_steps(other, trial["feedback"], trial["ratio"])
        verify_solution(other, trial, trial["feedback"]["steps"][-1], sigmas)
        rough = trial["heat"]
        require(rough["peak_turn"] == heat["peak_turn"], "hot spot changed turns")
        print(f"Coarse minus fine: {rough['peak_c'] - heat['peak_c']:.4f} K, "
              f"{trial['loss_w'] - steps[-1]['loss_w']:.3f} W")
    print(f"{len(steps)} iterations, copper {steps[0]['loss_w']:.3f} -> {steps[-1]['loss_w']:.3f} W, "
          f"turn residual {steps[-1]['residual_k']:.3g} K, field change {steps[-1]['field_change_k']:.3g} K")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, nargs="?", help="optional turn feedback walkthrough directory")
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--coarse", action="store_true", help="repeat with two cells per skin depth")
    args = parser.parse_args()
    try:
        check(args.engine.resolve(), args.folder, args.coarse)
    except (OSError, ValueError, ArithmeticError, KeyError, TypeError, csv.Error, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Turn feedback verification failed: {exc}\n")
