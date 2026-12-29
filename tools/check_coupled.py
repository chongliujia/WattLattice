#!/usr/bin/env python3
"""Recompute and independently check the band-limited DAB and foil study."""
import argparse
import cmath
from copy import deepcopy
import csv
import hashlib
import io
import json
import math
import os
from pathlib import Path
import subprocess
import zipfile


SCRIPT = Path(__file__).resolve()
ROOT = SCRIPT.parent.parent
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
ENGINE = TARGET / "release" / ("wl-engine.exe" if os.name == "nt" else "wl-engine")
FIXTURE = ROOT / "fixtures/ac/foil.json"
BINS = 16384
SQRT2 = math.sqrt(2)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def close(actual, expected, what, *, atol=1e-8, rtol=1e-8):
    if not (cmath.isfinite(actual) and cmath.isfinite(expected)
            and abs(actual - expected) <= atol + rtol * abs(expected)):
        raise ValueError(f"{what}: got {actual}, expected {expected}")


def encode(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False) + "\n").encode()


def table(rows):
    buffer = io.StringIO(newline="")
    writer = csv.DictWriter(buffer, fieldnames=rows[0], lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    return buffer.getvalue().encode()


def cases(template):
    for name, settings, branch in [
        ("default", {}, {}),
        ("h1", {"max_order": 1}, {}),
        ("h3", {"max_order": 3}, {}),
        ("h7", {"max_order": 7}, {}),
        ("hot", {"temperature_c": 100.}, {}),
        ("series", {}, {"external_uh": 2., "resistance_mohm": 12.}),
        ("unreachable", {}, {"target_w": 1_000_000.}),
    ]:
        case = deepcopy(template)
        case["settings"].update(coupled=True, **settings)
        case["window"]["dab"].update(branch)
        yield name, case


def sample(currents, phi, vin, vout):
    """Integrate against actual bipolar square waves, splitting at commutation.

    Currents are odd harmonics, hence i² and both instantaneous powers repeat
    after pi. On this half-cycle the secondary bridge changes sign at phi.
    """
    pin = pout = mean_square = peak = 0.
    for start, end, voltage in [(0., phi, -vout), (phi, math.pi, vout)]:
        step = (end - start) / BINS
        values = []
        for j in range(BINS):
            theta = start + (j + 0.5) * step
            values.append(SQRT2 * sum(z.real * math.sin(n * theta) + z.imag * math.cos(n * theta)
                                      for n, z in currents.items()))
        avg = math.fsum(values) * step / math.pi
        pin += vin * avg
        pout += voltage * avg
        mean_square += math.fsum(i * i for i in values) * step / math.pi
        peak = max(peak, max(map(abs, values)))
    return dict(pin_w=pin, pout_w=pout, rms_a=math.sqrt(mean_square), peak_a=peak)


def power_bound(point, harmonics):
    """Bound |Pout| for any phase using |I_k| <= (|V1_k| + |V2_k|) / |Z_k|."""
    v2 = point["ratio"] * point["vout_v"]
    bound = 0.
    for h in harmonics:
        if h["case"] != point["case"]:
            continue
        r = (h["rac_mohm"] + point["resistance_mohm"]) * 1e-3
        x = math.tau * h["frequency_hz"] * (h["leakage_uh"] + point["external_uh"]) * 1e-6
        bound += 8 * v2 * (point["vin_v"] + v2) / ((math.pi * h["order"])**2 * math.hypot(r, x))
    return bound


def turn_dc_mohm(case, sigma, ratio):
    """Primary-referred DC resistance of each series foil, in winding order."""
    w = case["window"]
    copper = (layer for layer in w["layers"] for _ in range(abs(layer["turns"])))
    for layer, conductivity in zip(copper, sigma, strict=True):
        n = layer["turns"]
        area_mm2 = layer["height_mm"] * layer["thickness_mm"] * case["settings"]["fill"] / abs(n)
        yield w["path_mm"][0] * 1e6 * (1 if n > 0 else ratio**2) / (area_mm2 * conductivity)


def field(h, window, sigma, ratio, current):
    """Reintegrate current, Joule loss and magnetic energy from Q1 cell moments."""
    sides = [layer["turns"] > 0 for layer in window["layers"] for _ in range(abs(layer["turns"]))]
    size = len(sides)
    if isinstance(sigma, (int, float)):
        sigma = [sigma] * size
    require(len(sigma) == size, "wrong number of turn conductivities")
    require(h["primary"] == sides and len(h["turn_loss_w"]) == size, "wrong winding split")
    x, y = h["x_mm"], h["y_mm"]
    require(len(h["cells"]) == (len(x) - 1) * (len(y) - 1), "wrong grid dimensions")
    amps, watts, b2, eddy = [0j] * size, [0.] * size, 0., 0.
    for index, cell in enumerate(h["cells"]):
        j, i = divmod(index, len(x) - 1)
        area = (x[i + 1] - x[i]) * (y[j + 1] - y[j])
        require(area > 0, "nonpositive cell area")
        volume = area * window["path_mm"][0]  # mm³
        b2 += cell["b_mt"] ** 2 * volume * 1e-15  # T² m³
        turn = cell["turn"]
        if turn is None:
            require(cell["loss_w_cm3"] == cell["j_a_mm2"] == 0, "loss in insulation")
            continue
        require(0 <= turn < size, "unknown turn index")
        amps[turn] += complex(cell["j_mean_re_a_mm2"], cell["j_mean_im_a_mm2"]) * area
        # j_a_mm2 is sqrt(mean |J|²). Squaring the complex mean loses eddy loss.
        density = cell["j_a_mm2"] ** 2 * 1e6 / sigma[turn]
        close(cell["loss_w_cm3"], density, "Joule loss density")
        watts[turn] += cell["j_a_mm2"] ** 2 * 1e3 * volume / sigma[turn]
        eddy += cell["eddy_a_mm2"] ** 2 * 1e3 * volume / sigma[turn]
    close(b2 * 1e6 / (4e-7 * math.pi * abs(current) ** 2), h["leakage_uh"], "field inductance")
    for i, primary in enumerate(sides):
        close(amps[i], current * (1 if primary else -ratio), f"turn {i+1} current", rtol=1e-7)
        close(watts[i], h["turn_loss_w"][i], f"turn {i+1} loss")
    close(math.fsum(watts), h["loss_w"], "integrated harmonic loss")
    close(eddy + h["dc_w"], h["loss_w"], "eddy plus uniform loss")
    return math.fsum(w for w, primary in zip(watts, sides) if primary)


def verify(name, case, result, *, turn_sigma=None):
    w, s = case["window"], case["settings"]
    op = w["dab"]
    if turn_sigma is None:
        schema = "wl.ac-foil-results.v2"
    elif (case.get("heat") or {}).get("assembly") is not None:
        schema = ("wl.ac-foil-results.v6" if case["heat"]["assembly"].get("local_loss")
                  else "wl.ac-foil-results.v5")
    elif (case.get("heat") or {}).get("transient") is not None:
        schema = "wl.ac-foil-results.v4"
    else:
        schema = "wl.ac-foil-results.v3"
    require(result.get("schema") == schema and result["source"] == "simulation"
            and result["included_i2_fraction"] is None, f"expected coupled {schema}")
    p, harmonics = result["coupled"], result["harmonics"]
    orders = list(range(1, s["max_order"] + 1, 2))
    require([h["order"] for h in harmonics] == orders and len(p["currents_a"]) == len(orders),
            "missing or reordered harmonics")
    turns = [layer["turns"] for layer in w["layers"]]
    ratio = sum(n for n in turns if n > 0) / -sum(n for n in turns if n < 0)
    if turn_sigma is None:
        sigma = 58e6 / (1 + 0.00393 * (s["temperature_c"] - 20))
        close(result["conductivity_s_m"], sigma, "conductivity")
        turn_sigma = [sigma] * sum(map(abs, turns))
    else:
        require("conductivity_s_m" not in result, "unexpected uniform conductivity")
    close(result["ratio"], ratio, "turns ratio")
    close(result["path_mm"], w["path_mm"][0], "window length")
    rdc_mohm = math.fsum(turn_dc_mohm(case, turn_sigma, ratio))
    for key in ("target_w", "peak_limit_a", "external_uh", "resistance_mohm"):
        close(p[key], op[key], key)
    phi = math.radians(p["phase_deg"])
    require(0 < phi <= math.pi / 2, "unexpected SPS phase")
    vin, vout = op["vin_v"], ratio * op["vout_v"]
    rext = op["resistance_mohm"] * 1e-3
    currents, rows, losses = {}, [], []
    for h, pair in zip(harmonics, p["currents_a"]):
        n = h["order"]
        hz = n * op["frequency_hz"]
        close(h["frequency_hz"], hz, "harmonic frequency")
        rac = h["rac_mohm"] * 1e-3
        require(rac > 0 and h["leakage_uh"] > 0, "nonpositive foil impedance")
        close(h["rdc_mohm"], rdc_mohm, "temperature-adjusted DC resistance")
        z = rext + rac + 1j * math.tau * hz * (op["external_uh"] + h["leakage_uh"]) * 1e-6
        current = 2 * SQRT2 / (math.pi * n) * (vin - vout * cmath.exp(-1j * n * phi)) / z
        currents[n] = current
        close(complex(*pair), current, f"H{n} RMS phasor")
        close(h["rms_a"], abs(current), f"H{n} current")
        close(h["loss_w"], abs(current) ** 2 * rac, f"H{n} copper loss")
        close(h["dc_w"], abs(current) ** 2 * rdc_mohm * 1e-3, f"H{n} DC loss")
        primary = field(h, w, turn_sigma, ratio, current)
        keys = ("order", "frequency_hz", "rms_a", "rac_mohm", "rdc_mohm",
                "leakage_uh", "skin_mm", "loss_w", "coarse_w")
        rows.append(dict(source="simulation", case=name, **{k: h[k] for k in keys},
                         i_re_a=pair[0], i_im_a=pair[1], primary_w=primary,
                         secondary_w=h["loss_w"] - primary, external_w=abs(current) ** 2 * rext))
        for i, loss in enumerate(h["turn_loss_w"]):
            losses.append(dict(source="simulation", case=name, order=n, turn=i+1,
                               winding="primary" if h["primary"][i] else "secondary", loss_w=loss))

    for key in ("loss_w", "primary_w", "secondary_w", "external_w"):
        expected = p[key] if key == "external_w" else result[key]
        close(math.fsum(row[key] for row in rows), expected, key)
    close(p["rms_a"], result["total_rms_a"], "band RMS")
    close(result["dc_w"], p["rms_a"] ** 2 * rdc_mohm * 1e-3, "band DC loss")
    close(p["pout_w"], op["target_w"], "power target")
    balance = p["pin_w"] - p["pout_w"] - p["external_w"] - result["loss_w"]
    close(balance, p["balance_w"], "reported power balance")
    close(balance, 0., "energy conservation", atol=1e-5)
    sampled = sample(currents, phi, vin, vout)
    for key, value in sampled.items():
        close(value, p[key], "time-domain " + key, atol=5e-5, rtol=5e-8)
    status = "BAND_PEAK_LIMIT" if sampled["peak_a"] > op["peak_limit_a"] else "BAND_LIMITED"
    require(result["excitation_status"] == status, "incorrect band peak status")
    keys = ("phase_deg", "pin_w", "pout_w", "external_w", "balance_w", "rms_a", "peak_a")
    point = dict(source="simulation", case=name, case_file=f"inputs/{name}.json",
                 temperature_c=None if "feedback" in result else s["temperature_c"],
                 max_order=s["max_order"], ratio=ratio,
                 **op, **{k: p[k] for k in keys}, status=status, loss_w=result["loss_w"],
                 primary_w=result["primary_w"], secondary_w=result["secondary_w"],
                 **{"sampled_" + k: v for k, v in sampled.items()})
    return point, rows, losses


def check_lower_bands(baselines):
    """Each reduced band needs its own 100 kW phase, not a trimmed full-band current."""
    require(set(baselines) == {1, 3, 5, 7}, "missing 20 °C zero-external-impedance cases")
    for order, (point, bands) in baselines.items():
        expected = list(range(1, order, 2))
        require(isinstance(bands, list) and len(bands) == len(expected),
                f"H{order}: expected lower bands {expected}")
        for n, band in zip(expected, bands):
            label = f"H{order} reduced to H{n}"
            require(type(band["max_order"]) is int and band["max_order"] == n,
                    f"{label}: incorrect order")
            reduced = band["point"]
            require(isinstance(reduced, dict), f"{label}: missing operating point")
            independent, _ = baselines[n]
            close(independent["target_w"], point["target_w"], f"{label} power target")
            for key in ("phase_deg", "rms_a", "peak_a"):
                close(reduced[key], independent[key], f"{label} {key}")
            close(reduced["copper_w"], independent["loss_w"], f"{label} copper loss")


NOTES = """# Coupled foil and DAB experiment

These are synthetic simulations of one 800 V / 320 V, 50 kHz design. Avoid
putting its harmonic, temperature or winding variants in different ML splits.
The 100 kW cases use a 300 mm straight window and a fixed copper temperature.
They omit end turns, core and switching losses, thermal feedback and hardware
calibration. Use the band-limited peak only for screening.

- `operating-points.csv` has one row per solved case. Positive power flows to
  the secondary. `pin_w - pout_w = loss_w + external_w` up to `balance_w`.
  The sampled columns independently integrate the reconstructed current
  against ideal square bridge voltages, splitting the period at commutations.
  At 20 °C without external impedance, the checker compares every lower-band
  result against a separate solve at the same 100 kW target.
- `harmonics.csv` lists primary-referred window impedances and RMS currents
  for the retained odd orders. The primary bridge rises at angle zero.
  Reconstruct current as sqrt(2) times the sum of
  `i_re_a*sin(k*theta) + i_im_a*cos(k*theta)` over orders k.
- `turn-loss.csv` lists losses in watts by case, order and turn. Turns start
  at 1 and follow the input layer sequence without restarting at the secondary.
  The checker reintegrates current and loss per turn from the full mesh.
- `inputs/unreachable.json` is a 1 MW rejection test with no operating point.
  The other input files correspond to the six rows in the operating table.
  Mesh cells and the optional constant-impedance reference are omitted.

From the matching WattLattice checkout, use Python 3.10+ and the standard library.
Choose an empty output directory.

```sh
cargo build --release --locked -p wl-studio --bin wl-engine
python3 -B tools/check_coupled.py runs/coupled --bundle
```

From the extracted archive, point the checker to your built engine.

```sh
python3 -B check_coupled.py ../recomputed --engine /path/to/target/release/wl-engine
```

On Windows use `py -3` for Python and `wl-engine.exe` for the engine.
To inspect all cell moments, pipe any solved input JSON into `wl-engine`.
Floating-point results may differ across platforms.
"""


def build(folder, engine, bundle):
    require(not folder.exists() or not any(folder.iterdir()), "choose an empty output directory")
    fixture = SCRIPT.with_name("foil.json") if SCRIPT.with_name("foil.json").is_file() else FIXTURE
    files = {"foil.json": fixture.read_bytes(), "check_coupled.py": SCRIPT.read_bytes(),
             "README.md": NOTES.encode()}
    template = json.loads(files["foil.json"])
    require(template["settings"]["dab"] and template["settings"]["max_order"] == 5
            and template["window"]["dab"]["target_w"] == 100000, "expected default foil fixture")
    points, harmonics, losses = [], [], []
    baselines = {}
    for name, case in cases(template):
        data = encode(case)
        files[f"inputs/{name}.json"] = data
        result = json.loads(subprocess.check_output([engine], input=data))
        if name == "unreachable":
            bound = power_bound(points[0], harmonics)
            require(0 < bound < case["window"]["dab"]["target_w"], "unverified 1 MW bound")
            require(set(result) == {"error"} and "无法达到目标功率" in result["error"],
                    "expected rejection of 1 MW target")
            print(f"unreachable  1 MW target rejected, upper bound {bound:.1f} W")
            continue
        require("error" not in result, f"{name}: {result.get('error')}")
        point, rows, turns = verify(name, case, result)
        if point["temperature_c"] == 20 and point["external_uh"] == point["resistance_mohm"] == 0:
            baselines[point["max_order"]] = point, result["coupled"]["lower_bands"]
        points.append(point)
        harmonics.extend(rows)
        losses.extend(turns)
        print(f"{name:11}  {point['phase_deg']:7.3f} deg  {point['peak_a']:7.2f} A peak  "
              f"{point['loss_w']:9.2f} W copper  {point['status']}")
        del result
    check_lower_bands(baselines)
    files["operating-points.csv"] = table(points)
    files["harmonics.csv"] = table(harmonics)
    files["turn-loss.csv"] = table(losses)
    files["manifest.json"] = encode(dict(
        schema="wl.coupled-study.v1", source="simulation", solved=len(points),
        rejected=["inputs/unreachable.json"], default_power_upper_bound_w=bound,
        midpoint_bins_per_interval=BINS,
        sha256={name: hashlib.sha256(data).hexdigest() for name, data in files.items()}))
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "inputs").mkdir(exist_ok=True)
    for name, data in files.items():
        (folder / name).write_bytes(data)
    if bundle:
        archive = folder / "WattLattice-coupled.zip"
        with zipfile.ZipFile(archive, "w") as output:
            for name, data in files.items():
                output.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)
        print(f"Created {archive.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="output directory")
    parser.add_argument("--engine", type=Path, default=ENGINE, help="path to a built wl-engine")
    parser.add_argument("--bundle", action="store_true", help="package the verified tables and inputs")
    args = parser.parse_args()
    if not args.engine.is_file():
        parser.error("build wl-engine with cargo build --release --locked -p wl-studio --bin wl-engine")
    try:
        build(args.directory, args.engine.resolve(), args.bundle)
    except (OSError, subprocess.CalledProcessError, ArithmeticError, ValueError, TypeError, KeyError) as exc:
        parser.exit(1, f"Coupled study failed: {exc}\n")


if __name__ == "__main__":
    main()
