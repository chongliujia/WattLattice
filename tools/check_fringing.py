#!/usr/bin/env python3
"""Reconstruct both open-circuit fields from complex nodal potentials and audit the per-turn CSV."""
import argparse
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
from check_local_loss import package
from check_thermal import ENGINE, run
from check_turn_feedback import verify_table

FIXTURE = ac.ROOT / "fixtures/ac/fringing.json"
BUNDLE = Path("WattLattice-fringing.zip")
MU_0 = 4e-7 * math.pi
GAUSS = [(1 + sign/math.sqrt(3))/2 for sign in (-1, 1)]


def node(axis, mm):
    i = min(range(len(axis)), key=lambda k: abs(axis[k] - mm))
    close(axis[i], mm, "missing mesh interface", atol=1e-10, rtol=1e-11)
    return i


def mesh(case, report):
    """Derive cell ownership and turn areas from the winding drawing."""
    w, spec = case["window"], case["fringing"]
    require(report["spec"] == spec, "wrong frame parameters")
    x, y = report["x_mm"], report["y_mm"]
    wall, gap, pad = spec["wall_mm"], spec["gap_mm"], spec["padding_mm"]
    for axis, key in ((x, "width_mm"), (y, "height_mm")):
        length = w[key]
        close(report[key], length, key)
        require(all(a < b for a, b in zip(axis, axis[1:])), "unordered mesh coordinates")
        close(axis[0], -wall-pad, "outer air boundary")
        close(axis[-1], length+wall+pad, "outer air boundary")
        for mm in (-wall, 0., length, length+wall):
            node(axis, mm)
    for offset in (-gap/2, 0., gap/2):
        node(y, w["height_mm"]/2 + offset)

    owner, foils, cursor = {}, [], 0.
    for layer in w["layers"]:
        cursor += layer["gap_before_mm"]
        count = abs(layer["turns"])
        pitch = layer["thickness_mm"]/count
        half = pitch*case["settings"]["fill"]/2
        bottom = layer["bottom_mm"]
        rows = range(node(y, bottom), node(y, bottom + layer["height_mm"]))
        for i in range(count):
            centre = cursor + (i + .5)*pitch
            for col in range(node(x, centre-half), node(x, centre+half)):
                for row in rows:
                    k = row*(len(x)-1) + col
                    require(k not in owner, "overlapping turns")
                    owner[k] = len(foils)
            foils.append((layer["turns"] > 0, w["width_mm"] - centre - half,
                          2*half*layer["height_mm"]*1e-6))
        cursor += layer["thickness_mm"]
    return owner, foils


def quadrature(indices, az, residual, dx, dy, mu, omega_sigma, mean_a, uniform):
    """2 x 2 Gauss rule on Q1 fields. Assemble ∫(∇N·∇A/μ - N J) dS at every node."""
    a, b, c, d = (az[i] for i in indices)
    current = 0j
    b2 = j2 = eddy2 = 0.
    for u in GAUSS:
        for v in GAUSS:
            shape = ((1-u)*(1-v), u*(1-v), (1-u)*v, u*v)
            grad_u = (v-1, 1-v, -v, v)
            grad_v = (u-1, -u, 1-u, u)
            gx = ((1-v)*(b-a) + v*(d-c))/dx
            gy = ((1-u)*(c-a) + u*(d-b))/dy
            value = (1-v)*((1-u)*a+u*b) + v*((1-u)*c+u*d)
            eddy = 1j*omega_sigma*(mean_a-value)
            j = uniform + eddy
            b2 += abs(gx)**2 + abs(gy)**2
            j2 += abs(j)**2
            eddy2 += abs(eddy)**2
            current += j
            for i, n in enumerate(indices):
                residual[n] += ((gx*grad_u[i]/dx + gy*grad_v[i]/dy)/mu - shape[i]*j)*dx*dy/4
    return b2/4, current/4, j2/4, eddy2/4


def field(report, name, owner, foils, sigma, length, target_mt=None, *, currents_a=None):
    """Recover circulating loss and both series voltages from the projected current constraints."""
    s, out = report["spec"], report[name]
    x, y = report["x_mm"], report["y_mm"]
    nx, ny = len(x), len(y)
    az = [complex(*pair) for pair in out["az_wb_m"]]
    require(len(az) == nx*ny and len(out["cells"]) == (nx-1)*(ny-1), "wrong field dimensions")
    wall = s["wall_mm"]
    width, height = report["width_mm"], report["height_mm"]
    row = node(y, height/2)*nx
    flux_mt = abs(az[row+node(x, 0.)] - az[row+node(x, -wall)])*1e6/wall
    if target_mt is not None:
        close(flux_mt, target_mt, f"{name} intact leg flux")
    close(out["b_rms_mt"], flux_mt, f"{name} reported flux")

    def element(index):
        r, c = divmod(index, nx-1)
        i = r*nx+c
        return ((i, i+1, i+nx, i+nx+1), (x[c+1]-x[c])*1e-3, (y[r+1]-y[r])*1e-3,
                (x[c]+x[c+1])/2, (y[r]+y[r+1])/2)

    size = len(foils)
    potential = [0j]*size
    for k, t in owner.items():
        ids, dx, dy, _, _ = element(k)
        potential[t] += sum(az[i] for i in ids)*dx*dy/4
    mean = [potential[t]/area for t, (_, _, area) in enumerate(foils)]
    if currents_a is None:
        require(out["primary_rms_a"] > 0., "missing primary excitation")
        currents_a = (out["primary_rms_a"], 0.)
    amps = [currents_a[0 if primary else 1] for primary, _, _ in foils]
    uniform = [amps[t]/area for t, (_, _, area) in enumerate(foils)]
    omega = math.tau*report["frequency_hz"]
    dc = math.fsum(abs(i)**2/foil[2] for i, foil in zip(amps, foils))*length/sigma
    voltages = [0j, 0j]
    for (primary, _, _), density, a in zip(foils, uniform, mean):
        voltages[0 if primary else 1] += length*(density/sigma + 1j*omega*a)
    source = sum(v*i.conjugate() for v, i in zip(voltages, currents_a, strict=True))
    currents, eddies, residual = [0j]*size, [0.]*size, [0j]*len(az)
    loss = reactive = 0.
    for k, cell in enumerate(out["cells"]):
        ids, dx, dy, cx, cy = element(k)
        t = owner.get(k)
        require(cell["turn"] == t, f"wrong turn at cell {k}")
        frame = -wall < cx < width+wall and -wall < cy < height+wall
        inside = 0 < cx < width and 0 < cy < height
        gap = name == "gapped" and cx > width and abs(cy-height/2) < s["gap_mm"]/2
        mu = MU_0*(s["mu_r"] if frame and not (inside or gap) else 1.)
        args = (omega*sigma, mean[t], uniform[t]) if t is not None else (0., 0j, 0.)
        b2, j, j2, eddy2 = quadrature(ids, az, residual, dx, dy, mu, *args)
        close(cell["b_mt"], math.sqrt(b2)*1e3, f"{name} B cell {k}")
        close(complex(cell["j_mean_re_a_mm2"], cell["j_mean_im_a_mm2"]), j*1e-6,
              f"{name} J cell {k}", atol=1e-7)
        close(cell["j_a_mm2"], math.sqrt(j2)*1e-6, f"{name} RMS J cell {k}", atol=1e-7)
        close(cell["eddy_a_mm2"], math.sqrt(eddy2)*1e-6, f"{name} eddy J cell {k}", atol=1e-7)
        close(cell["loss_w_cm3"], j2*1e-6/sigma, f"{name} density cell {k}", rtol=1e-7)
        volume = dx*dy*length
        reactive += omega*b2*volume/mu
        loss += j2*volume/sigma
        if t is not None:
            currents[t] += complex(cell["j_mean_re_a_mm2"], cell["j_mean_im_a_mm2"])*dx*dy*1e6
            eddies[t] += eddy2*volume/sigma
    peak = 0.
    for i, a in enumerate(az):
        if i % nx in (0, nx-1) or i // nx in (0, ny-1):
            close(a, 0., "outer Dirichlet boundary", atol=1e-15)
        else:
            peak = max(peak, abs(residual[i]))
    close(peak, 0., f"{name} nodal residual (A)", atol=1e-6)
    for t, current in enumerate(currents):
        close(current, amps[t], f"{name} turn {t+1} current", atol=1e-6)
    for key in ("balance_error", "current_error"):
        require(0 <= out[key] <= 1e-6, f"excess {key}")
    close(out["reactive_var"], reactive, "integrated magnetic energy")
    close(out["loss_w"], loss, "total copper loss")
    close(out["dc_w"], dc, "transport loss")
    close(out["eddy_w"], math.fsum(eddies), "circulating loss")
    close(loss, dc + math.fsum(eddies), "Joule decomposition")
    close(source.real, loss, "active power", rtol=1e-6)
    close(source.imag, reactive, "reactive power", rtol=1e-6)
    print(f"{name}: {out['primary_rms_a']:.6f} A RMS, {loss:.7f} W copper, "
          f"{out['eddy_w']:.7f} W circulating, max nodal residual {peak:.3g} A")
    return eddies, voltages


def verify(case, result):
    require(result.get("schema") == "wl.ac-foil-results.v7" and result["source"] == "simulation",
            result.get("error", "wrong output schema or source"))
    data = result["fringing"]
    owner, foils = mesh(case, data)
    op = case["window"]["dab"]
    np = sum(primary for primary, _, _ in foils)
    target = math.sqrt(2)*op["vin_v"]*1e9/(math.pi**2*op["frequency_hz"]*np*data["spec"]["area_mm2"])
    close(data["frequency_hz"], op["frequency_hz"], "frequency")
    close(data["target_b_rms_mt"], target, "square-wave fundamental flux")
    sigma = 58e6/(1 + 0.00393*(case["settings"]["temperature_c"] - 20))
    length = case["window"]["path_mm"][0]*1e-3
    fields = [field(data, name, owner, foils, sigma, length, target)[0] for name in ("closed", "gapped")]
    rows = []
    for t, (turn, foil, closed, gapped) in enumerate(zip(data["turns"], foils, *fields, strict=True), 1):
        require(turn["primary"] is foil[0], f"turn {t} winding")
        close(turn["clearance_mm"], foil[1], f"turn {t} clearance")
        close(turn["closed_eddy_w"], closed, f"turn {t} closed")
        close(turn["gapped_eddy_w"], gapped, f"turn {t} gapped")
        close(turn["delta_eddy_w"], gapped - closed, f"turn {t} difference")
        rows.append(dict(schema="wl.fringing-turns.v1", source="simulation", turn=t,
                         primary=str(turn["primary"]).lower(), clearance_mm=turn["clearance_mm"],
                         closed_eddy_w=turn["closed_eddy_w"], gapped_eddy_w=turn["gapped_eddy_w"],
                         delta_eddy_w=turn["delta_eddy_w"]))
    delta = math.fsum(row["delta_eddy_w"] for row in rows)
    close(data["delta_eddy_w"], delta, "total change in circulating loss")
    require(delta > 0 and math.isfinite(data["coarse_delta_eddy_w"]), "unexpected fixture response")
    print(f"{len(rows)} turns at {target:.6f} mT RMS, delta eddy {delta:+.7f} W "
          f"(coarse {data['coarse_delta_eddy_w']:+.7f} W)")
    return rows


def sweep(engine, case, result, rows):
    """Compare gap lengths. Re-mesh each gap with its own matched reference."""
    summary, turns = [], []
    for mm in (0.1, 0.2, 0.5, 1., 2.):
        if mm == case["fringing"]["gap_mm"]:
            data, table = result["fringing"], rows
        else:
            trial = deepcopy(case)
            trial["fringing"]["gap_mm"] = mm
            print(f"Right leg gap {mm:g} mm")
            output = run(engine, trial)
            table = verify(trial, output)
            data = output["fringing"]
        a, b = data["closed"], data["gapped"]
        summary.append(dict(schema="wl.fringing-sweep.v1", source="simulation", gap_mm=mm,
                            target_b_rms_mt=data["target_b_rms_mt"], closed_rms_a=a["primary_rms_a"],
                            gapped_rms_a=b["primary_rms_a"], closed_eddy_w=a["eddy_w"],
                            gapped_eddy_w=b["eddy_w"], delta_eddy_w=data["delta_eddy_w"],
                            coarse_delta_eddy_w=data["coarse_delta_eddy_w"]))
        turns.extend(dict(gap_mm=mm, **row) for row in table)
    return {"gap-sweep.csv": ac.table(summary), "gap-sweep-turns.csv": ac.table(turns)}


def sensitivity(engine, case, data):
    """Change one condition at a time, starting with the lower-resolution grid."""
    trial = deepcopy(case)
    trial["settings"]["resolution"] //= 2
    print("Reproducing coarse mesh")
    coarse = run(engine, trial)
    verify(trial, coarse)
    delta = coarse["fringing"]["delta_eddy_w"]
    close(delta, data["coarse_delta_eddy_w"], "independent coarse comparison")
    print("Doubling exterior padding on the coarse mesh")
    wide = deepcopy(trial)
    wide["fringing"]["padding_mm"] *= 2
    expanded = run(engine, wide)
    verify(wide, expanded)
    print(f"Change on refinement {100*(data['delta_eddy_w']/delta-1):+.4f}%, "
          f"on doubling padding {100*(expanded['fringing']['delta_eddy_w']/delta-1):+.4f}%")
    # A cut through air cannot perturb the solution. The two material
    # assignments must yield identical fields on the same computational grid.
    trial["fringing"]["mu_r"] = 1.
    air = run(engine, trial)
    require("fringing" in air, air.get("error", "missing air control"))
    control = air["fringing"]
    require(control["closed"] == control["gapped"]
            and control["delta_eddy_w"] == control["coarse_delta_eddy_w"] == 0.,
            "nonzero gap effect with unit relative permeability")


def dataset(result, rows, extra):
    data = result["fringing"]
    cases = [dict(source="simulation", case=name, gap_mm=data["spec"]["gap_mm"] if name == "gapped" else 0.,
                  **{k: data[name][k] for k in ("b_rms_mt", "primary_rms_a", "dc_w", "eddy_w",
                                                "loss_w", "reactive_var", "balance_error", "current_error")})
             for name in ("closed", "gapped")]
    files = {"fringing.json": FIXTURE.read_bytes(), "fringing.wlproj": FIXTURE.with_suffix(".wlproj").read_bytes(),
             "fringing-results.json": json.dumps(result, separators=(",", ":"), allow_nan=False).encode(),
             "comparison.csv": ac.table(cases), "fringing-turns.csv": ac.table(rows)}
    files["README.md"] = """# WattLattice open-secondary gap comparison

Reproduce with `wl-engine < fringing.json` or open `fringing.wlproj` in the workbench.
These paired simulations use a linear square-corner frame with a finite exterior
air box and zero outer A_z. Both use the same mesh and RMS flux density across
the intact left leg at mid-height. The target comes from the ideal primary
square-wave voltage fundamental. The right-hand gap changes the required current.
The difference includes that change. Keep it separate from the loaded DAB watts.

- `comparison.csv` gives no-load totals on the modelled straight length.
- `fringing-turns.csv` uses one-based turns. Clearance is the horizontal distance
  to the right window wall. Delta is gapped minus closed circulating copper loss.
- In `fringing-results.json`, use the `fringing` section. Nodes and cells run x
  fastest, with window origin (0, 0) and coordinates in mm. Complex A_z entries
  are [real, imaginary] in Wb/m. Cell turn indices start at zero. Phasors are
  RMS with exp(+jωt). The remaining top-level fields describe the loaded DAB.

No measured data or model of saturation, magnetic losses or end turns is included.
Keep these paired cases together in any train/test split.
""".encode()
    if extra:
        files.update(extra)
        files["README.md"] += """
The gap sweep repeats the same case at five gap lengths. To reproduce a row
change only `fringing.gap_mm` in `fringing.json`. For each length a new mesh is
used for both the gapped frame and its matching ungapped reference.
`gap-sweep.csv` reports one row per pair. Join `gap-sweep-turns.csv` by `gap_mm`.
The JSON field arrays correspond only to the original 1 mm pair.
""".encode()
    files["manifest.json"] = ac.encode(dict(
        schema="wl.fringing-study.v1", source="simulation",
        records={name: data.count(b"\n")-1 for name, data in files.items() if name.endswith(".csv")},
        sha256={name: hashlib.sha256(data).hexdigest() for name, data in files.items()}))
    return files


def check(engine, folder, turns, bundle, check_sensitivity):
    if bundle:
        require(not bundle.exists(), "choose a new ZIP for --bundle")
    case = json.loads(FIXTURE.read_bytes())
    for key in ("gap_mm", "padding_mm", "mu_r", "area_mm2", "wall_mm"):
        invalid = deepcopy(case)
        invalid["fringing"][key] = 0.
        require(set(run(engine, invalid)) == {"error"}, f"expected rejection for zero {key}")
    result = run(engine, case)
    rows = verify(case, result)
    baseline = {k: v for k, v in case.items() if k != "fringing"}
    loaded = run(engine, baseline)
    ac.verify("baseline", baseline, loaded)
    require({**loaded, "schema": result["schema"], "fringing": result["fringing"]} == result,
            "open-circuit comparison changed loaded DAB results")
    if folder:
        require(json.loads((folder / "fringing-input.json").read_bytes()) == case, "desktop input differs")
        require(json.loads((folder / "fringing-results.json").read_bytes()) == result, "desktop fields differ")
        verify_table(folder / "fringing-turns.csv", rows)
    if turns:
        verify_table(turns, rows)
    if check_sensitivity:
        sensitivity(engine, case, result["fringing"])
    if bundle:
        extra = sweep(engine, case, result, rows) if check_sensitivity else {}
        package(bundle, dataset(result, rows, extra))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", nargs="?", type=Path, help="optional workbench walkthrough directory")
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--turns", type=Path, metavar="CSV", help="check a workbench turn export")
    parser.add_argument("--sensitivity", action="store_true",
                        help="recheck mesh, padding and unit permeability, and include a five-gap sweep with --bundle")
    parser.add_argument("--bundle", type=Path, metavar="NEW_ZIP", nargs="?", const=BUNDLE,
                        help=f"write a verified simulation dataset (default: {BUNDLE})")
    args = parser.parse_args()
    try:
        check(args.engine.resolve(), args.folder, args.turns, args.bundle, args.sensitivity)
    except (OSError, ValueError, ArithmeticError, IndexError, KeyError, TypeError, csv.Error,
            zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Fringing verification failed: {exc}\n")
