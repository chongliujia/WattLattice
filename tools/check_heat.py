#!/usr/bin/env python3
"""Reintegrate the steady window temperature field and cross-check the desktop export."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess

import check_thermal as network
from check_coupled import ROOT, close, require

SAMPLE = ROOT / "fixtures/ac/dab-heat.json"


def verify_mapping(field, ac):
    """Validate the temperature grid and power projection against retained AC fields."""
    grid = max(ac["harmonics"], key=lambda h: h["order"])
    frame = field.get("assembly")
    require(field["primary"] == grid["primary"], "wrong winding")
    if frame is None:
        require(all(field[key] == grid[key] for key in ("x_mm", "y_mm")), "wrong mesh")
        turns = field["turn"]
    else:
        # Translation into the outer frame must leave the inner AC grid intact.
        d = frame["thickness_mm"]
        for axis in ("x_mm", "y_mm"):
            cells = [x for x in field[axis] if d-1e-9 <= x <= d+grid[axis][-1]+1e-9]
            for x, y in zip(cells, grid[axis], strict=True):
                close(x - d, y, "translated window coordinate")
        turns = [turn for turn, region in zip(field["turn"], frame["region"], strict=True)
                 if region != 4]
    require(turns == [c["turn"] for c in grid["cells"]], "wrong winding or mesh")
    for i, watts in enumerate(field["turn_loss_w"]):
        close(watts, sum(h["turn_loss_w"][i] for h in ac["harmonics"]), "mapped turn loss")
    close(field["source_w"], ac["loss_w"] + (frame["core_w"] if frame else 0.), "source sum")


def verify_field(field, path_mm, *, transient=None, previous_c=None, assembly=None):
    """Use Gauss quadrature for the weak form, independent of the band assembler."""
    x, y = field["x_mm"], field["y_mm"]
    nx, ny = len(x), len(y)
    t, source, turn = field["temperature_c"], field["source_w_cm3"], field["turn"]
    length = path_mm / 1000
    settings, ambient = field["settings"], field["ambient_c"]
    require(nx * ny == len(t) and (nx-1)*(ny-1) == len(source) == len(turn), "wrong array size")
    if transient is not None:
        require(len(previous_c) == len(t), "wrong previous temperature array size")
        capacity = [0.] * len(t)
    n = len(field["primary"])
    require(all(len(field[key]) == n for key in ("turn_mean_c", "turn_loss_w", "turn_peak_c")),
            "incomplete per-turn table")
    area, temp, loss = [0.] * n, [0.] * n, [0.] * n
    peak = [-math.inf] * n
    rhs = [0.] * len(t)
    core_w = 0.
    gauss = [0.5 - 0.5 / math.sqrt(3), 0.5 + 0.5 / math.sqrt(3)]
    for j, (bottom, top) in enumerate(zip(y, y[1:])):
        dy = top - bottom
        for i, (left, right) in enumerate(zip(x, x[1:])):
            dx = right - left
            c, a = j * (nx-1) + i, j * nx + i
            nodes = a, a+1, a+nx, a+nx+1
            u, v, w, z = (t[node] for node in nodes)
            # mm² times a length in m is numerically a volume in cm³.
            q = source[c] * dx * dy * length
            idx = turn[c]
            require(q >= 0, "invalid cell power")
            if assembly is not None:
                region = assembly["region"][c]
                k = assembly["k_w_mk"][region]
                if region == 4:
                    core_w += q
                elif region != 1:
                    require(q == 0, "heat source in insulation")
            elif idx is None:
                require(q == 0, "heat source outside copper")
                k = settings["insulation_w_mk"]
            else:
                k = settings["copper_w_mk"]
            if idx is not None:
                area[idx] += dx * dy
                temp[idx] += dx * dy * (u+v+w+z) / 4
                peak[idx] = max(peak[idx], u, v, w, z)
                loss[idx] += q
            for node in nodes:
                rhs[node] -= q / 4
            if transient is not None:
                # Row-summed Q1 mass gives each node a quarter of the cell's
                # heat capacity, including contributions from adjacent materials.
                cv = (assembly["capacity_j_m3k"][region] if assembly is not None else
                      transient["insulation_j_m3k" if idx is None else "copper_j_m3k"])
                quarter = cv * dx * dy * length * 1e-6 / 4
                for node in nodes:
                    capacity[node] += quarter
            for s in gauss:
                for r in gauss:
                    fx = k * length * ((v-u)*(1-r) + (z-w)*r) * dy / dx / 4
                    fy = k * length * ((w-u)*(1-s) + (z-v)*s) * dx / dy / 4
                    rhs[a] -= fx*(1-r) + fy*(1-s)
                    rhs[a+1] += fx*(1-r) - fy*s
                    rhs[a+nx] += -fx*r + fy*(1-s)
                    rhs[a+nx+1] += fx*r + fy*s
    outward = []
    for start, stride, axis in ((0, nx, y), (nx-1, nx, y), (0, 1, x), ((ny-1)*nx, 1, x)):
        watts = 0.
        for i, (lo, hi) in enumerate(zip(axis, axis[1:])):
            a = start + stride*i
            b = a + stride
            for s in gauss:
                delta = t[a]*(1-s) + t[b]*s - ambient
                power = settings["h_w_m2k"] * length * (hi-lo) * 0.001 * delta / 2
                rhs[a] += power*(1-s)
                rhs[b] += power*s
                watts += power
        outward.append(watts)
    for actual, expected in zip(field["outward_w"], outward, strict=True):
        close(actual, expected, "edge heat")
    storage = 0.
    if transient is not None:
        stored = math.fsum(c * (u - ambient) for c, u in zip(capacity, t))
        close(field["stored_j"], stored, "stored heat")
        for i, c in enumerate(capacity):
            watts = c * (t[i] - previous_c[i]) / transient["dt_s"]
            rhs[i] += watts
            storage += watts
        close(field["storage_w"], storage, "rate of heat storage")
    require(all(math.isfinite(r) and abs(r) < 1e-5 for r in rhs), "unbalanced Q1 node")
    for i in range(n):
        close(field["turn_loss_w"][i], loss[i], "turn loss")
        close(field["turn_mean_c"][i], temp[i] / area[i], "turn mean")
        close(field["turn_peak_c"][i], peak[i], "turn maximum")
    close(field["copper_mean_c"], sum(temp)/sum(area), "copper mean")
    if assembly is not None:
        close(core_w, assembly["core_w"], "mapped core loss")
    total = sum(loss) + core_w
    close(total, field["source_w"], "mapped source")
    close(field["balance_w"], total - sum(outward) - storage, "balance")
    close(sum(outward) + storage, total, "heat exchange", rtol=1e-7)
    close(field["peak_c"], max(peak), "maximum")
    i = x.index(field["peak_x_mm"])
    j = y.index(field["peak_y_mm"])
    close(field["peak_c"], t[j*nx+i], "hot spot location")
    adjacent = {turn[b*(nx-1)+a] for a in [i-1, i] for b in [j-1, j]
                if 0 <= a < nx-1 and 0 <= b < ny-1}
    require(field["peak_turn"] in adjacent, "wrong hot spot turn")
    return max(map(abs, rhs))


def verify(field, ac):
    verify_mapping(field, ac)
    residual = verify_field(field, ac["path_mm"], assembly=field.get("assembly"))
    print(f"{len(field['turn'])} cells, {len(field['primary'])} turns, peak {field['peak_c']:.4f} C "
          f"on turn {field['peak_turn']+1}, mean {field['copper_mean_c']:.4f} C, "
          f"max nodal residual {residual:.3g} W")


def verify_csv(path, field):
    with path.open(encoding="utf-8-sig", newline="") as file:
        reader = csv.DictReader(file, strict=True)
        require(reader.fieldnames == ("schema source turn winding winding_turn loss_w mean_c peak_c "
                                      "ambient_c copper_w_mk insulation_w_mk h_w_m2k").split(),
                "wrong temperature CSV header")
        count = [0, 0]
        for i, (row, primary) in enumerate(zip(reader, field["primary"], strict=True)):
            count[primary] += 1
            require(None not in row and row["schema"] == "wl.turn-temperatures.v1"
                    and row["source"] == "simulation" and int(row["turn"]) == i+1
                    and row["winding"] == ("primary" if primary else "secondary")
                    and int(row["winding_turn"]) == count[primary], "wrong turn identity")
            for key in ("loss_w", "mean_c", "peak_c"):
                close(float(row[key]), field["turn_" + key][i], key)
            for key, v in field["settings"].items():
                close(float(row[key]), v, key)
            close(float(row["ambient_c"]), field["ambient_c"], "ambient")


def check(engine, folder, coarse):
    case = json.loads(SAMPLE.read_bytes())
    if folder:
        require(json.loads((folder / "heat-input.json").read_bytes()) == case,
                "desktop inputs differ from fixture")
    out = network.run(engine, case)
    require("error" not in out, out.get("error"))
    network.check_network(case, out)
    field = out["ac"]["heat"]
    require(field["settings"] == case["ac"]["heat"]["settings"]
            and field["ambient_c"] == case["settings"]["ambient_c"], "wrong cooling inputs")
    verify(field, out["ac"])
    if folder:
        require(json.loads((folder / "heat-field.json").read_bytes()) == field,
                "desktop and engine fields differ")
        verify_csv(folder / "turn-temperatures.csv", field)
    if coarse:
        case["ac"]["settings"]["resolution"] = 2
        trial = network.run(engine, case)
        require("error" not in trial, trial.get("error"))
        network.check_network(case, trial)
        other = trial["ac"]["heat"]
        verify(other, trial["ac"])
        require(other["peak_turn"] == field["peak_turn"], "hot spot changed turns")
        print(f"Combined AC and thermal grid change {other['peak_c'] - field['peak_c']:.4f} K")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, nargs="?", help="optional heat walkthrough directory")
    parser.add_argument("--engine", type=Path, default=network.ENGINE)
    parser.add_argument("--coarse", action="store_true", help="repeat with two cells per skin depth")
    args = parser.parse_args()
    try:
        check(args.engine.resolve(), args.folder, args.coarse)
    except (OSError, ValueError, ArithmeticError, KeyError, TypeError, csv.Error, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Heat verification failed: {exc}\n")
