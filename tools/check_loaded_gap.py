#!/usr/bin/env python3
"""Audit the physical DAB two-port, reconstructed loaded fields and matching desktop exports."""
import argparse
import cmath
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
from check_fringing import field, mesh
from check_local_loss import package
from check_thermal import ENGINE, run
from check_turn_feedback import verify_table

FIXTURE = ac.ROOT / "fixtures/ac/loaded-gap.json"
BUNDLE = Path("WattLattice-loaded-gap.zip")
FRAMES = ("closed", "gapped")


def phasor(pair):
    re, im = pair
    z = complex(re, im)
    require(cmath.isfinite(z), "invalid phasor")
    return z


def excitation(op, phase, harmonic, name, voltages, amps):
    """Check terminal voltages from A_z against both bridges and the reported Z matrix."""
    n = harmonic["order"]
    k = 2*math.sqrt(2)/(math.pi*n)
    primary = k*op["vin_v"]
    secondary = k*op["vout_v"]*cmath.exp(-1j*n*phase)
    external = complex(op["resistance_mohm"]*1e-3, math.tau*harmonic["frequency_hz"]*op["external_uh"]*1e-6)
    ip, isec = amps
    vp, vs = voltages
    close(vp + external*ip, primary, f"{name} H{n} primary KVL")
    close(vs, secondary, f"{name} H{n} physical secondary KVL")
    a, b = harmonic[name]["port"]["impedance_ohm"]
    zpp, zps = map(phasor, a)
    zsp, zss = map(phasor, b)
    close(zps, zsp, f"{name} H{n} reciprocity")
    require(zpp.real > 0. and zss.real > 0. and zpp.real*zss.real >= zps.real**2,
            f"{name} H{n} non-passive winding")
    close(zpp*ip + zps*isec, vp, f"{name} H{n} primary matrix voltage")
    close(zsp*ip + zss*isec, vs, f"{name} H{n} secondary matrix voltage")
    return primary*ip.real, -(secondary*isec.conjugate()).real, external.real*abs(ip)**2


def verify_point(case, study, name, meshes, sigma):
    """Use one phase for all orders in this frame, with both currents into the dotted ends."""
    op = case["window"]["dab"]
    length = case["window"]["path_mm"][0]*1e-3
    point = study[name]
    phase = math.radians(point["phase_deg"])
    require(0. <= phase <= math.pi/2, "unexpected single phase shift")
    currents = {"primary": {}, "secondary": {}}
    watts, eddies = [[0.]*len(meshes[0][1]) for _ in range(2)]
    powers, rows, probes = [], [], []
    for h, (owner, foils) in zip(study["harmonics"], meshes, strict=True):
        n, out = h["order"], h[name]
        port = out["port"]
        ip, isec = (phasor(port[side+"_a"]) for side in currents)
        currents["primary"][n], currents["secondary"][n] = ip, isec
        close(abs(ip), out["primary_rms_a"], f"{name} H{n} winding current")
        e, v = field(h, name, owner, foils, sigma, length, currents_a=(ip, isec))
        powers.append(excitation(op, phase, h, name, v, (ip, isec)))
        probes.append(((ip, isec), v, port["impedance_ohm"]))
        for i, (turn, foil, reported, eddy) in enumerate(zip(h["turns"], foils, port["turn_loss_w"], e, strict=True)):
            require(turn["primary"] is foil[0], "wrong winding")
            close(turn["clearance_mm"], foil[1], "foil clearance")
            close(turn[name+"_eddy_w"], eddy, f"{name} H{n} circulating loss")
            current = ip if foil[0] else isec
            loss = eddy + abs(current)**2*length/(sigma*foil[2])
            close(reported, loss, f"{name} H{n} turn {i+1} copper")
            watts[i] += loss
            eddies[i] += eddy
        rows.append(dict(schema="wl.loaded-gap-harmonics.v1", source="simulation", case=name,
                         order=n, frequency_hz=h["frequency_hz"], primary_re_a=ip.real, primary_im_a=ip.imag,
                         secondary_re_a=isec.real, secondary_im_a=isec.imag,
                         **{k: out[k] for k in ("b_rms_mt", "loss_w", "dc_w", "eddy_w")}))

    for key, values in zip(("pin_w", "pout_w", "external_w"), zip(*powers), strict=True):
        close(point[key], math.fsum(values), name+" "+key)
    for side, wave in currents.items():
        close(point[side+"_rms_a"], math.sqrt(math.fsum(abs(i)**2 for i in wave.values())), side+" RMS")
        # Integrate the reconstructed wave against the actual bipolar voltage, split at commutation.
        sampled = ac.sample(wave, phase, op["vin_v"], op["vout_v"])
        close(point[side+"_peak_a"], sampled["peak_a"], side+" peak", atol=5e-5, rtol=5e-8)
        key, sign = ("pin_w", 1.) if side == "primary" else ("pout_w", -1.)
        close(point[key], sign*sampled[key], "time-domain "+key, atol=5e-5, rtol=5e-8)
    close(point["pout_w"], op["target_w"], name+" power target")
    close(point["loss_w"], math.fsum(watts), name+" total copper loss")
    close(point["eddy_w"], math.fsum(eddies), name+" total circulating loss")
    require(math.isfinite(point["coarse_loss_w"]) and point["coarse_loss_w"] > 0., "invalid coarse loss")
    residual = point["pin_w"] - point["pout_w"] - point["external_w"] - point["loss_w"]
    close(point["balance_w"], residual, name+" power balance")
    close(residual, 0., name+" energy conservation", atol=1e-5)
    print(f"{name}: phase {point['phase_deg']:.6f}°, {point['pout_w']:.3f} W delivered, "
          f"{point['loss_w']:.6f} W copper, {point['eddy_w']:.6f} W circulating")
    return watts, eddies, rows, probes


def verify(case, result):
    require(result.get("schema") == "wl.ac-foil-results.v8" and result["source"] == "simulation",
            result.get("error", "wrong output schema or source"))
    require(not {"heat", "coupled", "fringing", "harmonics"}.intersection(result), "ambiguous result fields")
    study = result["loaded_gap"]
    w, settings = case["window"], case["settings"]
    op = w["dab"]
    for key in ("target_w", "peak_limit_a"):
        close(study[key], op[key], key)
    sigma = 58e6/(1 + 0.00393*(settings["temperature_c"] - 20))
    close(result["conductivity_s_m"], sigma, "conductivity")
    close(result["path_mm"], w["path_mm"][0], "modeled straight length")
    harmonics = study["harmonics"]
    require([h["order"] for h in harmonics] == list(range(1, settings["max_order"] + 1, 2)), "harmonic band")
    meshes = []
    for h in harmonics:
        close(h["frequency_hz"], op["frequency_hz"]*h["order"], "harmonic frequency")
        require("target_b_rms_mt" not in h, "loaded frame should be voltage driven")
        meshes.append(mesh(case, h))
        close(h["delta_eddy_w"], h["gapped"]["eddy_w"] - h["closed"]["eddy_w"], "harmonic eddy change")
        require(math.isfinite(h["coarse_delta_eddy_w"]), "invalid coarse eddy change")
        for t in h["turns"]:
            close(t["delta_eddy_w"], t["gapped_eddy_w"] - t["closed_eddy_w"], "turn eddy change")
    foils = meshes[0][1]
    np = sum(t[0] for t in foils)
    close(result["ratio"], np/(len(foils)-np), "turns ratio")
    out = {name: verify_point(case, study, name, meshes, sigma) for name in FRAMES}
    turns = []
    for i, (turn, f) in enumerate(zip(study["turns"], foils, strict=True)):
        require(turn["primary"] is f[0], "turn winding")
        close(turn["clearance_mm"], f[1], "turn clearance")
        for name in FRAMES:
            close(turn[name+"_w"], out[name][0][i], name+" turn loss")
            close(turn[name+"_eddy_w"], out[name][1][i], name+" turn eddy loss")
        close(turn["delta_w"], turn["gapped_w"] - turn["closed_w"], "turn loss change")
        turns.append(dict(schema="wl.loaded-gap-turns.v1", source="simulation", turn=i+1,
                          primary=str(f[0]).lower(), **{k: turn[k] for k in (
                              "clearance_mm", "closed_w", "gapped_w", "delta_w", "closed_eddy_w", "gapped_eddy_w")}))
    gap, closed = study["gapped"], study["closed"]
    for key in ("loss_w", "eddy_w"):
        close(study["delta_"+key], gap[key] - closed[key], "total change "+key)
    close(study["coarse_delta_loss_w"], gap["coarse_loss_w"] - closed["coarse_loss_w"], "coarse delta")
    close(result["loss_w"], gap["loss_w"], "gapped total")
    close(result["dc_w"], gap["loss_w"] - gap["eddy_w"], "gapped transport")
    close(result["total_rms_a"], gap["primary_rms_a"], "gapped current")
    for winding, primary in [("primary_w", True), ("secondary_w", False)]:
        close(result[winding], math.fsum(t["gapped_w"] for t in study["turns"] if t["primary"] is primary), winding)
    status = "BAND_PEAK_LIMIT" if max(gap["primary_peak_a"], closed["primary_peak_a"]) > op["peak_limit_a"] else "BAND_LIMITED"
    require(result["excitation_status"] == status, "peak status")
    print(f"Loaded comparison: Δcopper {study['delta_loss_w']:+.7f} W, Δeddy {study['delta_eddy_w']:+.7f} W")
    return turns, out["closed"][2] + out["gapped"][2], {k: v[3] for k, v in out.items()}


def verify_matrix(engine, case, probes):
    """Two independent loads identify both columns of Z from the reconstructed voltages alone."""
    alt = deepcopy(case)
    alt["window"]["dab"].update(target_w=case["window"]["dab"]["target_w"]/2, resistance_mohm=25.)
    print("Cross-check with half power and a 25 mΩ external series resistor")
    _, _, other = verify(alt, run(engine, alt))
    for name in FRAMES:
        for first, second in zip(probes[name], other[name], strict=True):
            (a, b), volts, z = first
            (c, d), more, z2 = second
            det = a*d - b*c
            require(abs(det) > 1e-10*abs(a*d), "linearly dependent current vectors")
            for v, w, row, row2 in zip(volts, more, z, z2, strict=True):
                for measured, left, right in zip(((d*v - b*w)/det, (a*w - c*v)/det), row, row2, strict=True):
                    close(phasor(left), measured, name+" Z from two loaded fields")
                    close(phasor(right), measured, name+" external branch leaked into Z")


def verify_coarse(engine, case, study):
    """Re-run the coarser resolution as a standalone full study when available."""
    if case["settings"]["resolution"] != 4:
        return
    coarse = deepcopy(case)
    coarse["settings"]["resolution"] = 2
    print("Reproducing both coarse-mesh operating points at the original target")
    output = run(engine, coarse)
    verify(coarse, output)
    lower = output["loaded_gap"]
    for name in FRAMES:
        close(lower[name]["loss_w"], study[name]["coarse_loss_w"], name+" coarse watts")
    close(lower["delta_loss_w"], study["coarse_delta_loss_w"], "coarse difference")
    for h, low in zip(study["harmonics"], lower["harmonics"], strict=True):
        close(low["delta_eddy_w"], h["coarse_delta_eddy_w"], "coarse harmonic eddy change")


def dataset(result, turns, harmonics):
    data = result["loaded_gap"]
    points = [dict(source="simulation", case=name, **data[name]) for name in FRAMES]
    files = {"loaded-gap.json": FIXTURE.read_bytes(), "loaded-gap.wlproj": FIXTURE.with_suffix(".wlproj").read_bytes(),
             "loaded-results.json": json.dumps(result, separators=(",", ":"), allow_nan=False).encode(),
             "comparison.csv": ac.table(points), "loaded-turns.csv": ac.table(turns),
             "loaded-harmonics.csv": ac.table(harmonics)}
    files["README.md"] = """# WattLattice loaded DAB gap comparison

Run wl-engine with loaded-gap.json on stdin or open loaded-gap.wlproj.
Both cases deliver the same output power at separately solved phase shifts.
The right-leg cut changes the magnetic field and both winding currents.
All watts apply to the modeled straight length and the retained band.

- comparison.csv gives phase, currents and power for the intact and cut frames.
- loaded-turns.csv reports one-based turns and signed gapped minus closed
  copper loss. The eddy columns are already included in the total losses.
- loaded-harmonics.csv gives complex RMS winding currents and loss by order.
  Both physical currents enter dotted terminals. The primary bridge rising edge
  defines zero angle for the sine reference. The secondary voltage lags by
  order times phase. Z in the JSON excludes the external primary branch.
- loaded-results.json stores loaded_gap.harmonics in ascending odd order.
  Within each order both cases share the same mesh. Coordinates are in mm,
  cells and nodes run x fastest, and cell turn indices start at zero.
  Complex arrays use [real, imaginary]. Nodal A_z is in Wb/m.

The frame has constant permeability and finite air padding. The data are
simulated, with no magnetic loss, end turns, saturation or lab calibration.
Group both frames together in any train/test split.
""".encode()
    files["manifest.json"] = ac.encode(dict(
        schema="wl.loaded-gap-study.v1", source="simulation",
        records={name: data.count(b"\n")-1 for name, data in files.items() if name.endswith(".csv")},
        sha256={name: hashlib.sha256(data).hexdigest() for name, data in files.items()}))
    return files


def check(engine, folder, bundle):
    if bundle:
        require(not bundle.exists(), "choose a new ZIP for --bundle")
    case = json.loads(FIXTURE.read_bytes())
    result = run(engine, case)
    turns, harmonics, probes = verify(case, result)
    if folder:
        require(json.loads((folder / "loaded-input.json").read_bytes()) == case, "desktop input differs")
        require(json.loads((folder / "loaded-results.json").read_bytes()) == result, "desktop fields differ")
        verify_table(folder / "loaded-turns.csv", turns)
        verify_table(folder / "loaded-harmonics.csv", harmonics)
    verify_matrix(engine, case, probes)
    verify_coarse(engine, case, result["loaded_gap"])
    if bundle:
        package(bundle, dataset(result, turns, harmonics))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", nargs="?", type=Path, help="optional desktop walkthrough directory")
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--bundle", type=Path, metavar="NEW_ZIP", nargs="?", const=BUNDLE,
                        help=f"write a verified simulation dataset (default: {BUNDLE})")
    args = parser.parse_args()
    try:
        check(args.engine.resolve(), args.folder, args.bundle)
    except (OSError, ValueError, ArithmeticError, IndexError, KeyError, TypeError, csv.Error,
            zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Loaded gap verification failed: {exc}\n")
