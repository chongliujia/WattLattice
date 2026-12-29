#!/usr/bin/env python3
"""Compare 100 kW winding arrangements at two harmonic cutoffs using wl-engine."""
import argparse
from copy import deepcopy
import json
from pathlib import Path
import subprocess

import check_coupled as ac
import check_heat
import check_thermal as heat


def variants():
    fixtures = ac.ROOT / "fixtures/ac"
    template = json.loads((fixtures / "thermal.json").read_bytes())
    desktop = json.loads((fixtures / "dab-thermal.wlproj").read_bytes())
    for winding, series in (("P-S", 0), ("P-S-P", 0), ("P-S-P", 5)):
        for cutoff in (5, 7):
            case, project = deepcopy(template), deepcopy(desktop)
            window = case["ac"]["window"]
            layers = window["layers"]
            primary, secondary = layers
            design = project["design"]
            ac.require([primary["turns"], secondary["turns"]] == [20, -10]
                       and design["winding"]["order"][:3] == ["Primary", "Secondary", "Primary"]
                       and design["gap"] == secondary["gap_before_mm"], "unexpected foil fixture")
            if winding == "P-S-P":
                primary["turns"] //= 2
                primary["thickness_mm"] /= 2
                layers.append(dict(primary, gap_before_mm=design["gap"]))
                design["winding"]["count"] = 3
            inductor, = (p for p in project["circuit"]["parts"] if p["kind"] == "Inductor")
            inductor["value"] = window["dab"]["external_uh"] = series
            case["ac"]["settings"]["max_order"] = project["ac"]["max_order"] = cutoff
            yield f"{winding}-{series}uH-H{cutoff}", winding, case, project


def field_rows(name, f):
    counts = [0, 0]
    for i, primary in enumerate(f["primary"]):
        counts[primary] += 1
        yield dict(source="simulation", case=name, turn=i+1,
                   winding="primary" if primary else "secondary", winding_turn=counts[primary],
                   loss_w=f["turn_loss_w"][i], mean_c=f["turn_mean_c"][i],
                   peak_c=f["turn_peak_c"][i], ambient_c=f["ambient_c"], **f["settings"],
                   exceeds_conductivity_range=f["turn_peak_c"][i] > 180)


def generate(folder, engine, with_heat=False):
    ac.require(not folder.exists() or not any(folder.iterdir()), "choose an empty output directory")
    points, steps, harmonics, turns = [], [], [], []
    temperatures = []
    cooling = json.loads(check_heat.SAMPLE.read_bytes())["ac"]["heat"] if with_heat else None
    files = {}
    for name, winding, case, project in variants():
        if with_heat:
            project["heat"] = case["ac"]["heat"] = cooling
        result = heat.run(engine, case)
        ac.require(result.get("schema") == "wl.electrothermal-results.v1"
                   and result["source"] == "simulation", f"{name} failed {result.get('error')}")
        heat.check_network(case, result)
        # Verify the converged field at its actual copper temperature. Keep the
        # input file at ambient so a fresh run reproduces the entire iteration.
        hot = deepcopy(case["ac"])
        hot["settings"]["temperature_c"] = result["winding_c"]
        point, bands, losses = ac.verify(name, hot, result["ac"])
        ac.close(point["loss_w"], result["winding_w"], "heat source")
        ac.close(result["steps"][-1]["dc_w"], result["ac"]["dc_w"], "uniform loss")
        point.update(winding=winding, **case["settings"], core_c=result["core_c"],
                     core_w=result["core_w"], heat_balance_w=result["balance_w"],
                     dc_w=result["ac"]["dc_w"], steps=len(result["steps"]))
        point["winding_c"] = point.pop("temperature_c")
        if with_heat:
            field = result["ac"]["heat"]
            check_heat.verify(field, result["ac"])
            temperatures.extend(field_rows(name, field))
            point.update(field_file=f"fields/{name}.json", field_mean_c=field["copper_mean_c"],
                         field_peak_c=field["peak_c"], field_peak_turn=field["peak_turn"]+1,
                         exceeds_conductivity_range=field["peak_c"] > 180)
            files[point["field_file"]] = ac.encode(field)
        points.append(point)
        harmonics.extend(bands)
        turns.extend(losses)
        for number, step in enumerate(result["steps"], 1):
            steps.append(dict(source="simulation", case=name, iteration=number, **step))
        files[point["case_file"]] = ac.encode(case)
        files[f"projects/{name}.wlproj"] = ac.encode(project)
        print(f"{name}   {point['peak_a']:.2f} A   {point['loss_w']:.2f} W   "
              f"{point['winding_c']:.2f} / {point['core_c']:.2f} °C", flush=True)
    for name, rows in (("points", points), ("iterations", steps),
                       ("harmonics", harmonics), ("turns", turns)):
        files[f"{name}.csv"] = ac.table(rows)
    files["README.txt"] = (
        "WattLattice | 100 kW simulated winding comparison | wl.electrothermal.v1\n"
        "Run wl-engine with each inputs/*.json on stdin. Open projects/*.wlproj in AC Loss.\n"
        "Join CSV rows by case. Iterations are numerical trials, not time samples.\n"
        "Keep all six related variants in a single group for dataset splits.\n"
        "winding_c and core_c use a two-node network with illustrative thermal resistances.\n"
        "Fixed near-room N87 loss. Copper covers straight sections only. Peaks are band limited.\n"
        "No end turns, external inductor losses or hardware calibration.\n"
    ).encode()
    if with_heat:
        files["turn-temperatures.csv"] = ac.table(temperatures)
        files["README.txt"] += (
            "2D fields use independent edge cooling of the straight winding section.\n"
            "Do not add 2D rises to network temperatures. Local temperature is not fed back.\n"
            "Above 180 C exceeds the conductivity model. Treat those values as warnings.\n"
            "CSV turn indices start at 1. JSON turn indices start at 0. Arrays are x-fast.\n"
        ).encode()
    for name, data in files.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as output:
            output.write(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--engine", type=Path, default=heat.ENGINE)
    parser.add_argument("--heat", action="store_true", help="include verified 2D fields and turn temperatures")
    args = parser.parse_args()
    if not args.engine.is_file():
        parser.error("build with cargo build --locked -p wl-studio --bin wl-engine")
    try:
        generate(args.folder, args.engine.resolve(), args.heat)
    except (OSError, ValueError, TypeError, ArithmeticError, KeyError, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Thermal study failed: {exc}\n")
