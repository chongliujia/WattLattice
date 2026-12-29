#!/usr/bin/env python3
"""Audit steady and transient winding and core fields, with optional desktop and model comparisons."""
import argparse
from bisect import bisect_right
from copy import deepcopy
import csv
import hashlib
import json
import math
from pathlib import Path
import subprocess
import zipfile

import check_coupled as ac
from check_coupled import close, require
import check_heat
from check_thermal import ENGINE, core_loss, run
import check_transient as transient
import check_turn_feedback as turns

FIXTURE = ac.ROOT / "fixtures/ac/assembly.json"
REGIONS = ("filler", "copper", "turn", "layer", "core")


def verify_mesh(case, heat):
    """Classify cell centres from the winding drawing, independent of the AC turn mask."""
    w, cfg = case["window"], case["heat"]
    m, k, time = cfg["assembly"], cfg["settings"], cfg.get("transient")
    frame = heat["assembly"]
    conductivity = [k["insulation_w_mk"], k["copper_w_mk"], m["turn_w_mk"],
                    m["layer_w_mk"], m["core_w_mk"]]
    for name, actual, expected in zip(REGIONS, frame["k_w_mk"], conductivity, strict=True):
        close(actual, expected, f"{name} conductivity")
    if time is not None:
        capacity = [time["insulation_j_m3k"], time["copper_j_m3k"], m["turn_j_m3k"],
                    m["layer_j_m3k"], m["specific_j_kgk"] * m["density_kg_m3"]]
        for name, actual, expected in zip(REGIONS, frame["capacity_j_m3k"], capacity, strict=True):
            close(actual, expected, f"{name} volumetric heat capacity")
    else:
        require(frame.get("capacity_j_m3k") is None, "heat capacity in steady field")
    length, width, height = w["path_mm"][0], w["width_mm"], w["height_mm"]
    volume = case["core"]["mass_kg"] / m["density_kg_m3"] * 1e6  # cm³
    span = width + height
    d = (math.sqrt(span**2 + 4 * volume * 1000 / length) - span) / 4
    close(frame["thickness_mm"], d, "frame thickness")
    x, y = heat["x_mm"], heat["y_mm"]
    for axis, size in ((x, width), (y, height)):
        require(all(a < b for a, b in zip(axis, axis[1:])), "unordered coordinates")
        for i in range(9):
            close(axis[i], i*d/8, "near wall")
            close(axis[-i-1], size+2*d-i*d/8, "far wall")
    starts, ends, heights, layers = [], [], [], []
    cursor = 0.
    for index, layer in enumerate(w["layers"]):
        cursor += layer["gap_before_mm"]
        count = abs(layer["turns"])
        pitch = layer["thickness_mm"] / count
        for i in range(count):
            centre = cursor + (i + 0.5) * pitch
            half = pitch * case["settings"]["fill"] / 2
            starts.append(centre - half)
            ends.append(centre + half)
            heights.append((layer["bottom_mm"], layer["bottom_mm"] + layer["height_mm"]))
            layers.append(index)
        cursor += layer["thickness_mm"]

    volumes, core_cells, weights = [0.] * len(REGIONS), [], {}
    nx = len(x)
    require(len(frame["region"]) == len(heat["turn"]) == (nx-1)*(len(y)-1), "wrong cell count")
    for j, (bottom, top) in enumerate(zip(y, y[1:])):
        cy = (bottom+top)/2 - d
        present = [a <= cy <= b for a, b in heights]
        for i, (left, right) in enumerate(zip(x, x[1:])):
            cx = (left+right)/2 - d
            c = j*(nx-1) + i
            v = (right-left) * (top-bottom) * length / 1000
            region, turn = 0, None
            if not (0 <= cx <= width and 0 <= cy <= height):
                region = 4
                core_cells.append(c)
                a = j*nx + i
                for node in (a, a+1, a+nx, a+nx+1):
                    weights[node] = weights.get(node, 0.) + v/4
            else:
                t = bisect_right(starts, cx) - 1
                if t >= 0 and present[t]:
                    if cx <= ends[t]:
                        region, turn = 1, t
                    elif t+1 < len(layers) and present[t+1]:
                        region = 2 if layers[t] == layers[t+1] else 3
            require(frame["region"][c] == region and heat["turn"][c] == turn,
                    f"wrong region or turn at cell {c}")
            volumes[region] += v
    close(volumes[4], volume, "mass-derived core volume")
    close(sum(volumes[:4]), width * height * length / 1000, "window volume")
    return volumes, core_cells, weights


def transfer(row):
    """Positive when heat flows from winding window into the core."""
    return row["loss_w"] - (row["storage_w"] - row["core"]["storage_w"])


def verify_core(case, heat, row, previous_j, watts, mesh, density=None):
    volumes, cells, weights = mesh
    t, stats = row["temperature_c"], row["core"]
    cfg = case["heat"]
    close(row["core_w"], watts, "N87 loss")
    for c in cells:
        expected = watts / volumes[4] if density is None else density[c]
        close(row["source_w_cm3"][c], expected, f"core heat density {c}", atol=1e-10)
    mean = math.fsum(t[i]*v for i, v in weights.items()) / volumes[4]
    close(stats["mean_c"], mean, "core mean")
    close(stats["peak_c"], max(t[i] for i in weights), "core peak")
    x, y = heat["x_mm"], heat["y_mm"]
    p = y.index(stats["peak_y_mm"]) * len(x) + x.index(stats["peak_x_mm"])
    require(p in weights, "peak outside core")
    close(t[p], stats["peak_c"], "core peak position")
    if cfg.get("transient") is None:
        require(all(key not in data for data in (heat, stats) for key in ("storage_w", "stored_j")),
                "unexpected storage in steady solution")
        return None
    stored = case["core"]["mass_kg"] * cfg["assembly"]["specific_j_kgk"] * (mean - cfg["ambient_c"])
    rate = (stored - previous_j) / cfg["transient"]["dt_s"]
    close(stats["stored_j"], stored, "core stored heat")
    close(stats["storage_w"], rate, "core storage power")
    close(transfer(row), rate + row["outward_w"] - watts, "window to core power", atol=1e-5)
    return stored


def core_sources(case, frame, local):
    require(bool(case["heat"]["assembly"].get("local_loss")) == (local is not None)
            and ("local" in frame) == (local is not None), "missing or unexpected local heat sources")
    if local is not None:
        return local
    return core_loss(dict(ac=case, **case["core"]), frame), None


def verify(case, out, *, local=None):
    require("error" not in out, out.get("error"))
    cfg, heat = case["heat"], out["heat"]
    time, frame = cfg["transient"], heat["assembly"]
    steps = out["transient"]["steps"]
    require(time == out["transient"]["settings"] and len(steps) == time["steps"]
            and heat["settings"] == cfg["settings"] and heat["ambient_c"] == cfg["ambient_c"],
            "wrong time or thermal settings")
    require(frame["core"] == steps[-1]["core"], "final core summary differs from trace")
    watts, density = core_sources(case, frame, local)
    mesh = verify_mesh(case, heat)
    transient.verify_final(case, out, steps[-1])
    previous = [cfg["ambient_c"]] * len(heat["temperature_c"])
    dt = time["dt_s"]
    worst = energy = stored = core_j = 0.
    for i, row in enumerate(steps, 1):
        try:
            close(row["time_s"], i*dt, "interval end")
            close(row["load_pct"], time["initial_load_pct"] if i <= time["initial_steps"] else 100.,
                  "load command")
            transient.verify_point(case, row, out["ratio"])
            close(math.fsum(row["turn_loss_w"]), row["loss_w"], "copper loss")
            source = row["loss_w"] + watts
            field = {**heat, **{k: row[k] for k in transient.THERMAL},
                     "outward_w": row["edge_w"], "source_w": source}
            residual = check_heat.verify_field(field, out["path_mm"], transient=time,
                                               previous_c=previous, assembly=frame)
            worst = max(worst, residual)
            close(row["outward_w"], math.fsum(row["edge_w"]), "total cooling")
            close(row["storage_w"], (row["stored_j"] - stored)/dt, "storage power")
            energy += dt * (source - row["outward_w"])
            close(row["stored_j"], energy, "integrated energy", rtol=1e-7)
            core_j = verify_core(case, heat, row, core_j, watts, mesh, density)
            previous, stored = row["temperature_c"], row["stored_j"]
        except ValueError as exc:
            raise ValueError(f"time step {i}: {exc}") from exc
    print(f"{len(steps)} x {dt:g} s, peak copper {steps[-1]['peak_c']:.5f} C, "
          f"core {frame['core']['peak_c']:.5f} C, N87 {watts:.5f} W, stored {stored:.3f} J "
          f"(core {core_j:.3f} J), energy residual {energy-stored:.3g} J, max node {worst:.3g} W")
    return mesh[0]


def verify_steady(engine, case, *, local=None):
    steady = deepcopy(case)
    del steady["heat"]["transient"]
    out = run(engine, steady)
    require("error" not in out, out.get("error"))
    require("transient" not in out, "unexpected history in steady solution")
    heat, fb = out["heat"], out["feedback"]
    frame = heat["assembly"]
    watts, density = core_sources(steady, frame, local)
    mesh = verify_mesh(steady, heat)
    sigma = turns.verify_steps(steady, fb, out["ratio"])
    turns.verify_solution(steady, out, fb["steps"][-1], sigma)
    verify_core(steady, heat, {**heat, **frame}, None, watts, mesh, density)
    cooling = math.fsum(heat["outward_w"])
    close(cooling, watts + out["loss_w"], "steady cooling")
    print(f"Steady core peak {frame['core']['peak_c']:.5f} C, cooling {cooling:.5f} W, "
          f"balance {heat['balance_w']:.3g} W")
    return steady, out


def export_tables(out, volumes):
    frame = out["heat"]["assembly"]
    materials = [dict(schema="wl.thermal-materials.v1", source="simulation", id=i, region=name,
                      k_w_mk=frame["k_w_mk"][i], capacity_j_m3k=frame["capacity_j_m3k"][i],
                      volume_cm3=volumes[i]) for i, name in enumerate(REGIONS)]
    summary, records = [], []
    for i, row in enumerate(out["transient"]["steps"], 1):
        values = {k: row[k] for k in transient.COLUMNS}
        values["peak_turn"] += 1
        core = row["core"]
        summary.append(dict(schema="wl.thermal-transient.v2", source="simulation", step=i, **values,
                            core_w=row["core_w"], total_source_w=row["loss_w"] + row["core_w"],
                            core_mean_c=core["mean_c"], core_peak_c=core["peak_c"],
                            core_stored_j=core["stored_j"], core_storage_w=core["storage_w"],
                            window_to_core_w=transfer(row)))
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
    return {"materials.csv": materials, "transient.csv": summary, "turn-transient.csv": records}


def verify_exports(folder, case, out, tables):
    require(json.loads((folder / "assembly-input.json").read_bytes()) == case, "desktop input differs")
    require(json.loads((folder / "assembly-results.json").read_bytes()) == out, "desktop fields differ")
    for name, rows in tables.items():
        turns.verify_table(folder / name, rows)


def compare_models(engine, case, steps, directory):
    """Hold the electrical load and time grid fixed. Leave absent core data blank."""
    window, uniform = deepcopy(case), deepcopy(case)
    del window["core"], window["heat"]["assembly"]
    cfg = uniform["heat"]
    for material in ("turn", "layer"):
        cfg["assembly"][material + "_w_mk"] = cfg["settings"]["insulation_w_mk"]
        cfg["assembly"][material + "_j_m3k"] = cfg["transient"]["insulation_j_m3k"]
    models = {"window": window, "uniform": uniform, "assembly": case}
    rows = []
    for name, request in models.items():
        if name == "assembly":
            history = steps
        else:
            result = run(engine, request)
            if name == "window":
                history = transient.verify(request, result)
            else:
                verify(request, result)
                history = result["transient"]["steps"]
        for i, row in enumerate(history, 1):
            core = row.get("core", {})
            rows.append(dict(case=name, source="simulation", step=i, time_s=row["time_s"],
                             load_pct=row["load_pct"], pout_w=row["pout_w"], peak_turn=row["peak_turn"]+1,
                             peak_c=row["peak_c"], copper_mean_c=row["copper_mean_c"], loss_w=row["loss_w"],
                             core_w=row.get("core_w"), total_source_w=row["loss_w"] + row.get("core_w", 0.),
                             core_mean_c=core.get("mean_c"), core_peak_c=core.get("peak_c"),
                             core_stored_j=core.get("stored_j"), core_storage_w=core.get("storage_w"),
                             window_to_core_w=transfer(row) if core else None,
                             storage_w=row["storage_w"], outward_w=row["outward_w"], stored_j=row["stored_j"]))
    directory.mkdir(parents=True)
    for name, request in models.items():
        (directory / (name + ".json")).write_bytes(ac.encode(request))
    (directory / "traces.csv").write_bytes(ac.table(rows))
    print(f"{len(rows)} time points across {len(models)} models in {directory}")


def verify_errors(engine, case):
    for key in case["heat"]["assembly"]:
        invalid = deepcopy(case)
        invalid["heat"]["assembly"][key] = 0.
        require(set(run(engine, invalid)) == {"error"}, f"expected rejection of {key}=0")
    for key, value in (("material", "unknown"), ("area_mm2", 1000.), ("mass_kg", 0.)):
        invalid = deepcopy(case)
        invalid["core"][key] = value
        require(set(run(engine, invalid)) == {"error"}, f"expected rejection of {key}={value}")
    invalid = deepcopy(case)
    del invalid["core"]
    require(set(run(engine, invalid)) == {"error"}, "expected rejection without core parameters")
    invalid = deepcopy(case)
    del invalid["heat"]["assembly"]
    require(set(run(engine, invalid)) == {"error"}, "expected rejection without material properties")
    invalid = deepcopy(case)
    invalid["heat"]["feedback"] = False
    require(set(run(engine, invalid)) == {"error"}, "expected rejection without turn feedback")


def refine_models(engine, case, baseline, compare):
    """Match 12 physical endpoints for individual and combined refinements."""
    variants = {key: deepcopy(case) for key in ("dt5", "mesh4", "h7", "mesh4_h7")}
    variants["dt5"]["heat"]["transient"].update(dt_s=5., steps=24, initial_steps=6)
    variants["mesh4"]["settings"]["resolution"] = 4
    variants["h7"]["settings"]["max_order"] = 7
    variants["mesh4_h7"]["settings"].update(resolution=4, max_order=7)
    rows = []
    for name, request in variants.items():
        out = run(engine, request)
        verify(request, out)
        history = out["transient"]["steps"]
        stride = 2 if name == "dt5" else 1
        for old, new in zip(baseline, history[stride-1::stride], strict=True):
            require(old["time_s"] == new["time_s"] and old["load_pct"] == new["load_pct"],
                    "refinement changed the load schedule")
            rows.append(dict(case=name, source="simulation", time_s=new["time_s"],
                             load_pct=new["load_pct"], loss_w=new["loss_w"], core_w=new["core_w"],
                             peak_c=new["peak_c"], core_peak_c=new["core"]["peak_c"],
                             delta_copper_k=new["peak_c"] - old["peak_c"],
                             delta_core_k=new["core"]["peak_c"] - old["core"]["peak_c"]))
        print(f"{name} relative to assembly at 120 s, copper {rows[-1]['delta_copper_k']:+.5f} K, "
              f"core {rows[-1]['delta_core_k']:+.5f} K")
    if compare:
        for name, request in variants.items():
            (compare / (name + ".json")).write_bytes(ac.encode(request))
        (compare / "refinement.csv").write_bytes(ac.table(rows))


def bundle_study(directory, result, steady, tables, refine):
    """Write a portable dataset from audited results and known files only."""
    inputs = ["window", "uniform", "assembly"]
    if refine:
        inputs.extend(["dt5", "mesh4", "h7", "mesh4_h7"])
    files = {name: ac.table(rows) for name, rows in tables.items()}
    for name in inputs:
        files[name + ".json"] = (directory / (name + ".json")).read_bytes()
    files["traces.csv"] = (directory / "traces.csv").read_bytes()
    if refine:
        files["refinement.csv"] = (directory / "refinement.csv").read_bytes()
    files["assembly.wlproj"] = FIXTURE.with_suffix(".wlproj").read_bytes()
    files["steady.json"] = ac.encode(steady[0])
    for name, data in (("steady-results.json", steady[1]), ("assembly-results.json", result)):
        files[name] = json.dumps(data, separators=(",", ":"), allow_nan=False).encode()
    files["README.md"] = """# WattLattice winding and ferrite heat study

These are simulated data for a 50 kHz DAB. The load changes from 25 to 50 kW after
the first 30 seconds. The initial field is at 25 °C. Samples describe interval ends.

Open `assembly.wlproj` in the desktop workbench. For the command line use
`wl-engine < assembly.json` or `wl-engine < steady.json`. The steady solution
uses 50 kW. The two results files include fields, axes, materials and per-turn values.
Heat nodes and cells use x-fast indexing. Subtract the frame thickness from both
thermal coordinates to map into the winding window. JSON turn indices start at
zero and CSV turns at one. The material id starts at zero in both.

- `materials.csv` lists thermal properties and volumes keyed by `heat.assembly.region`.
- `transient.csv` and `turn-transient.csv` share a step index. Power is in W,
  temperature in °C and stored energy above ambient in J. Positive `window_to_core_w`
  means heat enters the frame. `loss_w` is copper loss and `core_w` is iron loss.
- `traces.csv` compares a window cooled on its perimeter, a ferrite frame with
  uniform insulation, and the same frame with separate turn and layer insulation.
  Empty core fields indicate a model without a frame.
- Optional `refinement.csv` matches the baseline endpoints. `dt5` halves the time
  step, `mesh4` doubles mesh resolution, `h7` includes orders 5 and 7, and
  `mesh4_h7` combines the last two. Deltas use the baseline assembly as reference.

The equal-volume ferrite frame assumes perfect contact and fixed, spatially uniform
N87 loss from a near-room triangular flux fit. Cooling and insulation are illustrative.
End turns and local magnetic loss variation are excluded. Numerical consistency
does not establish hardware accuracy. The cases share one geometry and correlated
time histories. Keep related samples together when splitting larger datasets.

See docs/validation.md section 26 in the WattLattice source tree for assumptions,
references and reproduction commands.
""".encode()
    files["manifest.json"] = ac.encode(dict(
        schema="wl.assembly-study.v1", source="simulation", refined=refine,
        records={name: data.count(b"\n") - 1 for name, data in files.items() if name.endswith(".csv")},
        sha256={name: hashlib.sha256(data).hexdigest() for name, data in files.items()}))
    path = directory / "WattLattice-assembly.zip"
    with zipfile.ZipFile(path, "x") as archive:
        for name, data in sorted(files.items()):
            archive.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)
    print(f"Verified data in {path}")


def check(engine, folder, compare, refine=False, bundle=False):
    if bundle and not compare:
        raise ValueError("specify a new --compare directory for --bundle")
    if compare and compare.exists():
        raise ValueError("choose a new directory for --compare")
    case = json.loads(FIXTURE.read_bytes())
    verify_errors(engine, case)
    result = run(engine, case)
    volumes = verify(case, result)
    tables = export_tables(result, volumes)
    if folder:
        verify_exports(folder, case, result, tables)
    steady = verify_steady(engine, case)
    if compare:
        compare_models(engine, case, result["transient"]["steps"], compare)
    if refine:
        refine_models(engine, case, result["transient"]["steps"], compare)
    if bundle:
        bundle_study(compare, result, steady, tables, refine)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", nargs="?", type=Path, help="optional assembly walkthrough directory")
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--compare", type=Path, metavar="NEW_DIRECTORY",
                        help="export matched window, uniform insulation and five-material histories")
    parser.add_argument("--refine", action="store_true",
                        help="also compare half steps, a finer mesh, higher harmonics and combined refinement")
    parser.add_argument("--bundle", action="store_true", help="also package verified data in --compare")
    args = parser.parse_args()
    try:
        check(args.engine.resolve(), args.folder, args.compare, args.refine, args.bundle)
    except (OSError, ValueError, ArithmeticError, IndexError, KeyError, TypeError,
            csv.Error, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Assembly verification failed: {exc}\n")
