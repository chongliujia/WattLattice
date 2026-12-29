#!/usr/bin/env python3
"""Audit the isolated core FEM, triangular loss integral and projection onto the transient heat grid."""
import argparse
from bisect import bisect_left, bisect_right
from copy import deepcopy
import csv
import hashlib
import json
import math
from pathlib import Path
import subprocess
import zipfile

import check_assembly as assembly
import check_coupled as ac
from check_coupled import close, require
from check_thermal import ENGINE, core_loss, run
from check_turn_feedback import verify_table

FIXTURE = ac.ROOT / "fixtures/ac/local-loss.json"
BUNDLE = "WattLattice-local-loss.zip"


def core_input(case):
    window, core = case["window"], case["core"]
    op = window["dab"]
    return dict(schema="wl.core-fem.v1", geometry=core["geometry"],
                window_mm=[window["width_mm"], window["height_mm"]],
                area_mm2=core["area_mm2"], material=core["material"],
                turns=sum(max(0, layer["turns"]) for layer in window["layers"]),
                volts=op["vin_v"], frequency_hz=op["frequency_hz"])


def triangle_field(points, az, cell):
    """Recover B = (dAz/dy, -dAz/dx) from the three nodal potentials."""
    i, j, k = cell["ids"]
    x, y = points[i]
    dx, dy = points[j][0] - x, points[j][1] - y
    ex, ey = points[k][0] - x, points[k][1] - y
    det = dx*ey - dy*ex
    require(det > 0 and not cell["air"], "invalid ferrite triangle")
    u, v = az[j] - az[i], az[k] - az[i]
    bx, by = (dx*v - ex*u)*1e6/det, (dy*v - ey*u)*1e6/det
    close(cell["b_mt"][0], bx, "Bx")
    close(cell["b_mt"][1], by, "By")
    return det / 2, math.hypot(bx, by)


def integrate(case, fem, frame):
    local, core = frame["local"], case["core"]
    points = fem["points_mm"]
    require(local["points_mm"] == points and len(fem["az_wb_m"]) == len(points)
            and local["iterations"] == fem["iterations"], "core mesh or iteration mismatch")
    close(local["residual_a"], fem["residual_a"], "core residual", atol=1e-12)
    ref = dict(core_w=local["reference_w"], peak_mt=frame["peak_mt"])
    core_loss(dict(ac=case, **core), ref)
    close(fem["mean_mt"], frame["peak_mt"], "nominal flux density")
    hz = case["window"]["dab"]["frequency_hz"]
    samples = [triangle_field(points, fem["az_wb_m"], cell) for cell in fem["cells"]]
    area = math.fsum(a for a, _ in samples)
    rows = []
    for i, (field, loss, (a, b)) in enumerate(zip(fem["cells"], local["cells"], samples, strict=True)):
        require(loss["ids"] == field["ids"] and 15. <= b <= 60., f"invalid triangle {i}")
        # NETL N87, Eq. 5 and Table 5. Use |B| in T and frequency in Hz.
        specific = 8.13979798102726e-6 * hz**1.72243554136948 * (b/1000)**2.09754521642878
        mass = core["mass_kg"] * a / area
        n0, n1, n2 = field["ids"]
        # Explicit addition uses the desktop's rounding order on all Python versions.
        x, y = ((points[n0][j]+points[n1][j]+points[n2][j])/3 for j in (0, 1))
        row = dict(schema="wl.local-core-loss.v1", source="simulation", triangle=i,
                   n0=n0, n1=n1, n2=n2, x_mm=x, y_mm=y, b_mt=b, specific_w_kg=specific,
                   mass_kg=mass, loss_w=mass*specific)
        for key in ("b_mt", "specific_w_kg", "mass_kg", "loss_w"):
            close(loss[key], row[key], f"triangle {i} {key}", atol=1e-12, rtol=1e-9)
        rows.append(row)
    watts = math.fsum(row["loss_w"] for row in rows)
    close(math.fsum(c["mass_kg"] for c in local["cells"]), core["mass_kg"], "core mass")
    close(local["total_w"], watts, "integrated core loss")
    close(frame["core_w"], watts, "applied core loss")
    close(local["min_mt"], min(b for _, b in samples), "minimum flux density")
    close(local["max_mt"], max(b for _, b in samples), "maximum flux density")
    close(fem["max_core_mt"], local["max_mt"], "standalone peak flux density")
    return rows, watts


def polygons(vertices, window, g, d):
    """Unroll the rounded corners onto square corners, splitting at the 45° seam."""
    w, h = window["width_mm"]/2, window["height_mm"]/2
    r = g["radius_mm"]
    a, b = w - r, h - r
    stretch = d / g["wall_mm"]
    cx, cy = (sum(v)/3 for v in zip(*vertices))
    sx, sy = math.copysign(1., cx), math.copysign(1., cy)
    if abs(cx) <= a:
        yield [(x+w+d, h+d+sy*(h+(abs(y)-h)*stretch)) for x, y in vertices]
        return
    if abs(cy) <= b:
        yield [(w+d+sx*(w+(abs(x)-w)*stretch), y+h+d) for x, y in vertices]
        return
    polar = []
    for x, y in vertices:
        dx, dy = abs(x)-a, abs(y)-b
        polar.append((math.atan2(dy, dx)*4/math.pi, r+(math.hypot(dx, dy)-r)*stretch))
    for side in (-1, 1):
        part = []
        for (u, radius), (v, end) in zip(polar, polar[1:]+polar[:1]):
            if side*(u-1) >= 0:
                part.append((u, radius))
            if (u-1)*(v-1) < 0:
                part.append((1., radius + (end-radius)*(1-u)/(v-u)))
        if len(part) >= 3:
            yield [(w+d+sx*(a+min(1., 2-u)*radius), h+d+sy*(b+min(1., u)*radius))
                   for u, radius in part]


def overlap(polygon, x0, x1, y0, y1):
    """Green's theorem. Integrate x clipped to [0, width] along edges inside the y strip."""
    width, area = x1-x0, 0.
    for (ax, ay), (bx, by) in zip(polygon, polygon[1:]+polygon[:1]):
        low, high = max(y0, min(ay, by)), min(y1, max(ay, by))
        if low >= high:
            continue
        slope = (bx-ax)/(by-ay)
        p, q = sorted((ax-x0 + slope*(low-ay), ax-x0 + slope*(high-ay)))
        if q <= 0:
            continue
        if p >= width:
            mean = width
        elif p >= 0 and q <= width:
            mean = (p+q)/2
        else:
            left, right = max(0., p), min(width, q)
            mean = ((right-left)*(right+left)/2 + width*max(0., q-width))/(q-p)
        area += math.copysign(high-low, by-ay) * mean
    return abs(area)


def project(case, heat, rows, watts):
    """Reconstruct every heat cell from magnetic triangles without using the reported scale."""
    frame = heat["assembly"]
    local = frame["local"]
    x, y = heat["x_mm"], heat["y_mm"]
    coverage, integral = [0.] * len(frame["region"]), [0.] * len(frame["region"])
    for row in rows:
        vertices = [local["points_mm"][row[key]] for key in ("n0", "n1", "n2")]
        for poly in polygons(vertices, case["window"], case["core"]["geometry"], frame["thickness_mm"]):
            px, py = zip(*poly)
            for j in range(max(0, bisect_right(y, min(py))-1), min(len(y)-1, bisect_left(y, max(py)))):
                for i in range(max(0, bisect_right(x, min(px))-1), min(len(x)-1, bisect_left(x, max(px)))):
                    c = j*(len(x)-1)+i
                    a = overlap(poly, x[i], x[i+1], y[j], y[j+1])
                    coverage[c] += a
                    integral[c] += a * row["specific_w_kg"]
    rho = case["heat"]["assembly"]["density_kg_m3"]
    density, power = {}, []
    for c, region in enumerate(frame["region"]):
        if region != 4:
            close(coverage[c], 0., "projected heat inside window", atol=1e-10)
            continue
        j, i = divmod(c, len(x)-1)
        area = (x[i+1]-x[i]) * (y[j+1]-y[j])
        close(coverage[c], area, f"coverage at cell {c}", atol=1e-10)
        density[c] = integral[c] / area * rho * 1e-6
        power.append(density[c] * area * case["window"]["path_mm"][0] * 1e-3)
    scale = watts / math.fsum(power)
    close(local["scale"], scale, "thermal projection scale")
    return {c: value*scale for c, value in density.items()}


def verify(engine, case, result, *, steady=False):
    require("error" not in result, result.get("error"))
    fem = run(engine, core_input(case))
    require("error" not in fem, fem.get("error"))
    heat = result["heat"]
    rows, watts = integrate(case, fem, heat["assembly"])
    density = project(case, heat, rows, watts)
    volumes = assembly.verify(case, result, local=(watts, density))
    local = heat["assembly"]["local"]
    print(f"{len(rows)} triangles, {local['min_mt']:.5f} to {local['max_mt']:.5f} mT, "
          f"{watts:.6f} W, uniform reference {local['reference_w']:.6f} W, "
          f"{len(density)} core heat cells, scale {local['scale']:.7f}")
    if steady:
        # The voltage drive, material fit and magnetic mesh remain fixed.
        _, solved = assembly.verify_steady(engine, case, local=(watts, density))
        require(solved["heat"]["assembly"]["local"] == local
                and all(solved["heat"][axis] == heat[axis] for axis in ("x_mm", "y_mm")),
                "steady solve changed the fixed magnetic field or thermal grid")
    # Keep the original floating-point values for the dataset after auditing
    # the per-triangle values and overlap projection independently.
    for row, cell in zip(rows, local["cells"], strict=True):
        for key in ("b_mt", "specific_w_kg", "mass_kg", "loss_w"):
            row[key] = cell[key]
    return rows, volumes


def verify_errors(engine, case):
    for key, value in (("toroid", True), ("gap_mm", 0.2), ("mesh_mm", 0.)):
        invalid = deepcopy(case)
        invalid["core"]["geometry"][key] = value
        require(set(run(engine, invalid)) == {"error"}, f"expected rejection of {key}={value}")
    for key in ("geometry", "local_loss"):
        invalid = deepcopy(case)
        section = invalid["core"] if key == "geometry" else invalid["heat"]["assembly"]
        del section[key]
        require(set(run(engine, invalid)) == {"error"}, f"expected rejection without {key}")
    # Both nominal flux densities are in range. Only individual elements
    # cross the fit limits, so a check of the mean alone cannot pass this test.
    for volts in (560., 1000.):
        invalid = deepcopy(case)
        invalid["window"]["dab"]["vin_v"] = volts
        fem = run(engine, core_input(invalid))
        require(15 <= fem["mean_mt"] <= 60 and
                any(not 15 <= math.hypot(*c["b_mt"]) <= 60 for c in fem["cells"]),
                "expected a locally out-of-domain example")
        require(set(run(engine, invalid)) == {"error"}, f"expected rejection at {volts} V")


def comparison(models):
    """Align all three histories on the same physical interval ends."""
    summary, traces = [], []
    baseline = models["uniform"][1]["transient"]["steps"]
    for name, (case, result) in models.items():
        frame = result["heat"]["assembly"]
        local = frame.get("local", {})
        steps = result["transient"]["steps"]
        reference = baseline[-1]["core_w"]
        close(local.get("reference_w", reference), reference, "uniform reference")
        for i, (old, row) in enumerate(zip(baseline, steps, strict=True), 1):
            require(old["time_s"] == row["time_s"] and old["load_pct"] == row["load_pct"],
                    "comparison changed time or load")
            close(old["pout_w"], row["pout_w"], "matched output power")
            traces.append(dict(case=name, source="simulation", step=i, time_s=row["time_s"],
                               load_pct=row["load_pct"], pout_w=row["pout_w"], loss_w=row["loss_w"],
                               core_w=row["core_w"], total_source_w=row["loss_w"]+row["core_w"],
                               peak_turn=row["peak_turn"]+1, peak_c=row["peak_c"],
                               core_mean_c=row["core"]["mean_c"], core_peak_c=row["core"]["peak_c"],
                               delta_copper_k=row["peak_c"]-old["peak_c"],
                               delta_core_k=row["core"]["peak_c"]-old["core"]["peak_c"],
                               window_to_core_w=assembly.transfer(row), outward_w=row["outward_w"],
                               storage_w=row["storage_w"], stored_j=row["stored_j"]))
        summary.append(dict(case=name, source="simulation", time_s=steps[-1]["time_s"],
                            mesh_mm=case["core"].get("geometry", {}).get("mesh_mm"),
                            triangles=len(local.get("cells", [])), nominal_mt=frame["peak_mt"],
                            min_mt=local.get("min_mt"), max_mt=local.get("max_mt"), scale=local.get("scale"),
                            reference_w=reference, core_w=frame["core_w"],
                            delta_loss_pct=100*(frame["core_w"]/reference-1),
                            peak_c=traces[-1]["peak_c"], core_peak_c=traces[-1]["core_peak_c"],
                            delta_copper_k=traces[-1]["delta_copper_k"], delta_core_k=traces[-1]["delta_core_k"]))
    return {"comparison.csv": ac.table(summary), "traces.csv": ac.table(traces)}


def dataset(models, rows, trace):
    case, result = models["local"]
    files = comparison(models)
    for name, (request, _) in models.items():
        files[name + ".json"] = ac.encode(request)
    files["local-loss.wlproj"] = FIXTURE.with_suffix(".wlproj").read_bytes()
    files["local-results.json"] = json.dumps(result, separators=(",", ":"), allow_nan=False).encode()
    files["core-fem.json"] = ac.encode(core_input(case))
    files["local-loss.csv"] = ac.table(rows)
    files["transient.csv"] = ac.table(trace)
    files["README.md"] = """# WattLattice local N87 loss study

These simulations share one geometry, a 50 kHz DAB and a 25 °C initial field.
The load changes from 25 to 50 kW at 30 s. Measurements are unavailable.

Open `local-loss.wlproj` in the desktop workbench or run `wl-engine < local.json`.
`local-results.json` contains the complete baseline solution. Use
`wl-engine < core-fem.json` to reproduce the isolated magnetic field.

- `uniform.json` uses one loss density throughout the equivalent thermal frame.
- `local.json` uses a 2 mm magnetic mesh and `fine.json` uses 1 mm.
  Both integrate the near-room N87 fit on each triangle at fixed voltage.
  The heat grid stays fixed. The model excludes gaps and temperature-dependent
  iron loss. These comparisons do not establish hardware accuracy.
- `comparison.csv` compares final values and `traces.csv` compares interval
  endpoints. Differences use the uniform model as reference. Empty fields
  identify quantities absent from that model. CSV turn numbers start at one.
- `local-loss.csv` gives one row per baseline magnetic triangle. Triangle and
  node indices start at zero. Look up the vertices in
  `heat.assembly.local.points_mm` in the results file. The x and y columns
  give centroids relative to the window centre. Here `loss_w` is triangle loss.
- In `traces.csv` and `transient.csv`, `loss_w` is copper loss and `core_w` is
  total iron loss. Positive `window_to_core_w` means heat enters the frame.
  Stored energy is relative to ambient. Thermal cells use x-fast indexing
  from (0, 0) at the outer corner. In the workbench y runs right and x runs down.
  The projected heat sources use W/cm³ in JSON and mW/cm³ in the plot.

Each triangle receives a share of the core mass proportional to its area.
The thermal projection redistributes specific loss by overlap and applies
one global correction to retain total watts. The near-room fit uses the
50% duty coefficients in NETL's EPCOS N87 characterization, page 6, Table 5
(https://www.netl.doe.gov/projects/files/mnznferritematerialepcosn87_093018.pdf).
The model requires 10 to 200 kHz and 15 to 60 mT in every triangle.
Keep the three correlated
cases together when splitting larger datasets.
""".encode()
    files["manifest.json"] = ac.encode(dict(
        schema="wl.local-loss-study.v1", source="simulation",
        records={name: data.count(b"\n")-1 for name, data in files.items() if name.endswith(".csv")},
        sha256={name: hashlib.sha256(data).hexdigest() for name, data in files.items()}))
    return files


def package(path, files):
    with zipfile.ZipFile(path, "x") as archive:
        for name, data in sorted(files.items()):
            archive.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)
    with zipfile.ZipFile(path) as archive:
        require(set(archive.namelist()) == set(files)
                and all(archive.read(name) == data for name, data in files.items()), "bundle mismatch")
    print(f"Verified data in {path}")


def check(engine, folder, compare, bundle):
    if bundle is True:
        require(compare is not None, "provide --compare NEW_DIRECTORY or --bundle ZIP")
        bundle = compare / BUNDLE
    if compare:
        require(not compare.exists(), "choose a new directory for --compare")
    if bundle:
        require(not bundle.exists() and bundle != compare, "choose a new ZIP for --bundle")
    case = json.loads(FIXTURE.read_bytes())
    verify_errors(engine, case)
    result = run(engine, case)
    rows, volumes = verify(engine, case, result, steady=True)
    trace = assembly.export_tables(result, volumes)["transient.csv"]
    if folder:
        require(json.loads((folder / "local-input.json").read_bytes()) == case, "desktop input differs")
        require(json.loads((folder / "local-results.json").read_bytes()) == result, "desktop fields differ")
        verify_table(folder / "local-loss.csv", rows)
        verify_table(folder / "transient.csv", trace)
    uniform = deepcopy(case)
    del uniform["core"]["geometry"], uniform["heat"]["assembly"]["local_loss"]
    base = run(engine, uniform)
    assembly.verify(uniform, base)
    close(result["heat"]["assembly"]["local"]["reference_w"], base["heat"]["assembly"]["core_w"],
          "uniform reference")
    if compare or bundle:
        fine = deepcopy(case)
        fine["core"]["geometry"]["mesh_mm"] /= 2
        refined = run(engine, fine)
        verify(engine, fine, refined)
        files = dataset({"uniform": (uniform, base), "local": (case, result), "fine": (fine, refined)},
                        rows, trace)
        if compare:
            compare.mkdir(parents=True)
            for name, data in files.items():
                (compare / name).write_bytes(data)
            print(f"Three matched histories in {compare}")
        if bundle:
            package(bundle, files)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", nargs="?", type=Path, help="optional local loss walkthrough directory")
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--compare", type=Path, metavar="NEW_DIRECTORY",
                        help="export matched uniform, local and refined core solutions")
    parser.add_argument("--bundle", type=Path, metavar="ZIP", nargs="?", const=True,
                        help="write a verified ZIP, by default in the comparison directory")
    args = parser.parse_args()
    try:
        check(args.engine.resolve(), args.folder, args.compare, args.bundle)
    except (OSError, ValueError, ArithmeticError, IndexError, KeyError, TypeError, csv.Error,
            zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Local loss verification failed: {exc}\n")
