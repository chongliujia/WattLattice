#!/usr/bin/env python3
"""Check the DAB load step, backward-Euler heat fields, energy and optional desktop exports."""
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
import check_turn_feedback as turns


FIXTURE = ac.ROOT / "fixtures/ac/transient.json"
COLUMNS = ("time_s load_pct iterations peak_turn peak_c copper_mean_c loss_w dc_w outward_w "
           "storage_w stored_j balance_w rms_a phase_deg peak_a residual_k field_change_k").split()
THERMAL = ("temperature_c source_w_cm3 turn_mean_c turn_peak_c turn_loss_w peak_turn peak_c "
           "peak_x_mm peak_y_mm copper_mean_c stored_j storage_w balance_w").split()


def verify_point(case, row, ratio):
    """Check the power target and the resistance of every foil at this time."""
    op = case["window"]["dab"]
    close(row["pout_w"], op["target_w"] * row["load_pct"] / 100, "load target")
    close(row["external_w"], op["resistance_mohm"] * 1e-3 * row["rms_a"]**2, "external loss")
    close(row["pin_w"], row["pout_w"] + row["external_w"] + row["loss_w"], "DAB power")
    require(0 < row["rms_a"] <= row["peak_a"] and 0 < row["phase_deg"] <= 90, "invalid DAB point")
    trial = row["turn_temperature_c"]
    require(all(case["heat"]["ambient_c"] <= t <= 180 for t in trial)
            and row["peak_c"] <= 180, "temperature outside conductivity range")
    resistances = ac.turn_dc_mohm(case, map(turns.sigma, trial), ratio)
    uniform = [r * 1e-3 * row["rms_a"]**2 for r in resistances]
    close(row["dc_w"], math.fsum(uniform), "uniform loss")
    for dc, total in zip(uniform, row["turn_loss_w"], strict=True):
        require(total >= dc - 1e-8, "turn loss below uniform-current bound")
    error = max(abs(x-y) for x, y in zip(trial, row["turn_mean_c"], strict=True))
    close(row["residual_k"], error, "maximum turn residual", atol=1e-10)
    require(1 <= row["iterations"] <= 32 and error <= 0.001 and 0 <= row["field_change_k"] <= 0.001,
            "unconverged step")


def verify_final(case, out, row):
    """Only the last interval retains the full harmonic fields."""
    heat, fb = out["heat"], out["feedback"]
    require(all(heat[key] == row[key] for key in THERMAL)
            and heat["outward_w"] == row["edge_w"], "last field differs from history")
    require(len(fb["steps"]) == row["iterations"] and fb["tolerance_k"] == 0.001,
            "incorrect final iteration count or tolerance")
    require(all(row[k] == value for k, value in fb["steps"][-1].items()),
            "last electrical trial differs from history")
    turns.compare(fb["turn_temperature_c"], row["turn_temperature_c"], "final AC inputs")
    sigma = list(map(turns.sigma, row["turn_temperature_c"]))
    turns.compare(fb["turn_conductivity_s_m"], sigma, "final conductivity")
    ac.verify("transient", case, out, turn_sigma=sigma)
    check_heat.verify_mapping(heat, out)
    for key in ("pin_w", "pout_w", "external_w", "phase_deg", "rms_a", "peak_a"):
        close(row[key], out["coupled"][key], "last DAB " + key)
    for key in ("loss_w", "dc_w"):
        close(row[key], out[key], "last " + key)


def verify(case, out):
    require("error" not in out, out.get("error"))
    cfg, heat = case["heat"], out["heat"]
    time = cfg["transient"]
    steps = out["transient"]["steps"]
    require(time == out["transient"]["settings"] and len(steps) == time["steps"]
            and heat["settings"] == cfg["settings"] and heat["ambient_c"] == cfg["ambient_c"],
            "wrong time, thermal or material settings")
    verify_final(case, out, steps[-1])
    previous = [cfg["ambient_c"]] * len(heat["temperature_c"])
    dt = time["dt_s"]
    worst = energy = stored = 0.
    for i, row in enumerate(steps, 1):
        try:
            close(row["time_s"], i * dt, "interval end")
            pct = time["initial_load_pct"] if i <= time["initial_steps"] else 100.
            close(row["load_pct"], pct, "load step")
            verify_point(case, row, out["ratio"])
            # Topology and material data are common to every time slice.
            field = {**heat, **{key: row[key] for key in THERMAL},
                     "outward_w": row["edge_w"], "source_w": row["loss_w"]}
            residual = check_heat.verify_field(field, out["path_mm"], transient=time, previous_c=previous)
            worst = max(worst, residual)
            close(row["outward_w"], math.fsum(row["edge_w"]), "total cooling")
            close(row["storage_w"], (row["stored_j"] - stored) / dt, "storage power")
            energy += dt * (row["loss_w"] - row["outward_w"])
            close(row["stored_j"], energy, "integrated energy", rtol=1e-7)
            previous, stored = row["temperature_c"], row["stored_j"]
        except ValueError as exc:
            raise ValueError(f"time step {i}: {exc}") from exc
    print(f"{len(steps)} x {dt:g} s, peak {steps[-1]['peak_c']:.5f} C, "
          f"stored {stored:.3f} J, energy residual {energy-stored:.3g} J, max node {worst:.3g} W")
    return steps


def verify_exports(folder, case, out):
    require(json.loads((folder / "transient-input.json").read_bytes()) == case,
            "desktop input differs")
    require(json.loads((folder / "transient-trace.json").read_bytes()) == out["transient"],
            "desktop trace differs")
    summary, records = [], []
    for i, row in enumerate(out["transient"]["steps"], 1):
        values = {k: row[k] for k in COLUMNS}
        values["peak_turn"] += 1
        summary.append(dict(schema="wl.thermal-transient.v1", source="simulation", step=i, **values))
        counts = [0, 0]
        for j, primary in enumerate(out["heat"]["primary"]):
            counts[primary] += 1
            trial = row["turn_temperature_c"][j]
            records.append(dict(schema="wl.turn-transient.v1", source="simulation", step=i,
                                time_s=row["time_s"], load_pct=row["load_pct"], turn=j+1,
                                winding="primary" if primary else "secondary", winding_turn=counts[primary],
                                ac_temperature_c=trial, conductivity_s_m=turns.sigma(trial),
                                mean_c=row["turn_mean_c"][j], peak_c=row["turn_peak_c"][j],
                                loss_w=row["turn_loss_w"][j]))
    turns.verify_table(folder / "transient.csv", summary)
    turns.verify_table(folder / "turn-transient.csv", records)


def verify_steady(engine, case):
    """Large steps test the fixed point, not the accuracy of the warm-up trajectory."""
    long = deepcopy(case)
    long["heat"]["transient"].update(steps=4, dt_s=3600., initial_steps=0)
    last = verify(long, run(engine, long))[-1]
    del long["heat"]["transient"]
    out = run(engine, long)
    require("error" not in out, out.get("error"))
    fb = out["feedback"]
    sigma = turns.verify_steps(long, fb, out["ratio"])
    turns.verify_solution(long, out, fb["steps"][-1], sigma)
    delta = max(abs(a-b) for a, b in zip(last["temperature_c"], out["heat"]["temperature_c"], strict=True))
    require(delta <= fb["tolerance_k"], "full-load transient missed the steady solution")
    close(last["loss_w"], out["loss_w"], "steady loss", rtol=1e-5)
    print(f"Steady limit: max field difference {delta:.3g} K, steady loss {out['loss_w']:.3f} W")


def verify_errors(engine, case):
    for key, value in [("dt_s", 0), ("initial_steps", case["heat"]["transient"]["steps"]),
                       ("steps", 121), ("initial_load_pct", 0),
                       ("copper_j_m3k", 0), ("insulation_j_m3k", -1)]:
        invalid = deepcopy(case)
        invalid["heat"]["transient"][key] = value
        require(set(run(engine, invalid)) == {"error"}, f"expected rejection of {key}={value}")
    invalid = deepcopy(case)
    invalid["heat"]["feedback"] = False
    require(set(run(engine, invalid)) == {"error"}, "expected rejection without turn feedback")


def compare_profiles(engine, case, base_steps, directory):
    """Export the operating profiles separately from the spatial arrays."""
    columns = ("time_s load_pct pout_w peak_c copper_mean_c loss_w storage_w "
               "outward_w stored_j peak_a rms_a phase_deg iterations").split()
    rows = []
    inputs = {}
    for name, order, resolution in (("sample", 3, 2), ("step-down", 3, 2),
                                    ("fine", 3, 4), ("harmonics", 7, 4)):
        request = deepcopy(case)
        request["settings"].update(resolution=resolution, max_order=order)
        if name == "step-down":
            request["window"]["dab"]["target_w"] = 50000.
            request["heat"]["transient"].update(initial_load_pct=200., initial_steps=6)
        inputs[name] = request
        steps = base_steps if name == "sample" else verify(request, run(engine, request))
        if name == "step-down":
            require(steps[6]["storage_w"] < 0 and steps[-1]["peak_c"] < steps[5]["peak_c"],
                    "expected cooling after 100 to 50 kW load reduction")
        for index, row in enumerate(steps, 1):
            rows.append([name, "simulation", index, row["peak_turn"]+1] + [row[k] for k in columns])
    directory.mkdir(parents=True)
    for name, request in inputs.items():
        (directory / (name + ".json")).write_text(json.dumps(request, indent=2), encoding="utf-8")
    with (directory / "traces.csv").open("w", newline="", encoding="utf-8") as file:
        writer = csv.writer(file)
        writer.writerow(["case", "source", "step", "peak_turn"] + columns)
        writer.writerows(rows)
    print(f"{len(rows)} time points across {len(inputs)} profiles in {directory}")


def check(engine, folder, refine, steady, compare=None):
    if compare and compare.exists():
        raise ValueError("choose a new directory for --compare")
    case = json.loads(FIXTURE.read_bytes())
    verify_errors(engine, case)
    out = run(engine, case)
    steps = verify(case, out)
    if folder:
        verify_exports(folder, case, out)
    # Reproduce the first interval with an equivalent nominal power instead
    # of a load percentage. This also exposes the initial DAB fields for audit.
    first = deepcopy(case)
    first["window"]["dab"]["target_w"] *= steps[0]["load_pct"] / 100
    first["heat"]["transient"].update(steps=1, initial_steps=0)
    replay = verify(first, run(engine, first))[0]
    require(all(v == replay[k] for k, v in steps[0].items() if k != "load_pct"),
            "first interval differs from direct power command")
    if refine:
        fine = deepcopy(case)
        t = fine["heat"]["transient"]
        t.update(dt_s=t["dt_s"]/2, steps=t["steps"]*2, initial_steps=t["initial_steps"]*2)
        other = verify(fine, run(engine, fine))
        changes = []
        for old, new in zip(steps, other[1::2], strict=True):
            require(old["time_s"] == new["time_s"] and old["load_pct"] == new["load_pct"],
                    "refinement shifted the load change")
            changes.append(new["peak_c"] - old["peak_c"])
        print(f"Half step: final peak change {changes[-1]:+.5f} K, "
              f"max absolute peak change {max(map(abs, changes)):.5f} K")
    if steady:
        verify_steady(engine, case)
    if compare:
        compare_profiles(engine, case, steps, compare)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, nargs="?", help="optional transient walkthrough directory")
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--refine", action="store_true", help="halve the step at fixed load times")
    parser.add_argument("--steady", action="store_true", help="check the full-load steady limit")
    parser.add_argument("--compare", type=Path, metavar="NEW_DIRECTORY",
                        help="export load, mesh and harmonic comparisons")
    args = parser.parse_args()
    try:
        check(args.engine.resolve(), args.folder, args.refine, args.steady, args.compare)
    except (OSError, ValueError, ArithmeticError, IndexError, KeyError, TypeError,
            csv.Error, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Transient verification failed: {exc}\n")
