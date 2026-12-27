"""Check the two default WattLattice circuit exports against wl-engine and physics."""
import argparse
import csv
import hashlib
import io
import json
import math
import os
from pathlib import Path
import subprocess
import zipfile


ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "target/release" / ("wl-engine.exe" if os.name == "nt" else "wl-engine")
CHANNELS = {
    "DAB": ["primary_a", "bridge_primary_v", "bridge_secondary_referred_v"],
    "RLC": ["series_a", "source_v", "capacitor_v"],
}
FILES = tuple(f"circuit-{mode.lower()}{suffix}" for mode in CHANNELS
              for suffix in (".wlproj", "-input.json", "-results.json", ".csv"))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def close(actual, expected, field, rel=1e-10):
    if not (type(actual) in (int, float) and math.isfinite(actual)
            and math.isclose(actual, expected, rel_tol=rel, abs_tol=1e-9)):
        raise ValueError(f"{field} expected {expected!r}, got {actual!r}")


def replay(engine, raw):
    run = subprocess.run([engine], input=raw, stdout=subprocess.PIPE, check=True, timeout=60)
    result = json.loads(run.stdout)
    require("error" not in result, f"wl-engine failed: {result.get('error')}")
    return result


def check_exports(files, mode, engine):
    prefix = f"circuit-{mode.lower()}"
    project = json.loads(files[prefix + ".wlproj"])
    raw = files[prefix + "-input.json"]
    case = json.loads(raw)
    out = json.loads(files[prefix + "-results.json"])
    require(project["schema"] == "wl.desktop.v1" and project["circuit_mode"] is True
            and case["schema"] == "wl.circuit.v1" and project["circuit"] == case["graph"],
            f"{mode} project and input graph must match")
    require(out["schema"] == "wl.circuit-results.v1" and out["mode"] == mode
            and out["source"] == "simulation", f"unexpected {mode} output metadata")
    cli = replay(engine, raw)
    require(out.keys() == cli.keys(), f"{mode} result fields differ from wl-engine")
    for key, ref in cli.items():
        if key == "trace":
            continue
        if isinstance(ref, (float, int)):
            close(out[key], ref, f"{mode} CLI {key}")
        else:
            require(out[key] == ref, f"{mode} CLI {key} differs")

    rows = csv.reader(io.StringIO(files[prefix + ".csv"].decode("utf-8")), strict=True)
    header = ["schema", "source", "mode", "status", "time_us"] + CHANNELS[mode]
    require(next(rows, None) == header, f"unexpected {mode} CSV header")
    data = list(rows)
    require(len(data) == len(cli["trace"]) == len(out["trace"]) > 1,
            f"{mode} CSV, results and CLI must have the same number of samples")
    metadata = ["wl.circuit-waveforms.v1", "simulation", mode, out["status"]]
    for n, (row, sample, ref) in enumerate(zip(data, out["trace"], cli["trace"]), 2):
        require(len(row) == 8 and row[:4] == metadata and len(sample) == len(ref) == 4,
                f"{mode} invalid row {n}")
        for field, voltage, value, expected in zip(header[4:], row[4:], sample, ref):
            close(value, expected, f"{mode} CLI row {n} {field}")
            close(float(voltage), value, f"{mode} CSV row {n} {field}")
    return project["design"], case, out


def spectral_leakage(window):
    """Neumann cosine expansion for the default two rectangular winding blocks.

    Equal and opposite ampere-turns cancel the constant mode. Both layers share
    the same vertical profile, so the Fourier coefficients separate by axis.
    """
    w, h = window["width_mm"], window["height_mm"]
    p, s = window["layers"]
    x1 = p["gap_before_mm"]
    x2 = x1 + p["thickness_mm"] + s["gap_before_mm"]

    def mean(k, x, size):
        return (math.sin(k * (x + size)) - math.sin(k * x)) / (k * size)

    energy = 0.
    for m in range(1, 193):
        kx = math.pi * m / w
        amp = p["turns"] * (mean(kx, x1, p["thickness_mm"])
                            - mean(kx, x2, s["thickness_mm"]))
        # Centered y profiles have only even cosine modes.
        vertical = 1 / kx**2
        for n in range(2, 193, 2):
            ky = math.pi * n / h
            vertical += 2 * mean(ky, p["bottom_mm"], p["height_mm"])**2 / (kx**2 + ky**2)
        energy += 2 * amp**2 * vertical
    return 0.4 * math.pi * energy / (w * h) * window["path_mm"][0] * 1e-3


def check_dab(design, case, out, engine):
    graph = case["graph"]
    parts = graph["parts"]
    kinds = sorted(p["kind"] for p in parts)
    require(kinds == sorted(["Source", "Primary", "Inductor", "Resistor", "Transformer",
                             "Secondary", "Sink"]) and graph["manual_phase"] is False
            and all(p["value"] == 0 for p in parts if p["kind"] in ("Inductor", "Resistor")),
            "expected the default power-controlled DAB without external impedance")
    window = case["window"]
    op = window["dab"]
    bottom = (design["height"] - design["coil"]) / 2
    layers = [{"turns": turns, "gap_before_mm": gap, "thickness_mm": thickness,
               "height_mm": design["coil"], "bottom_mm": bottom}
              for turns, gap, thickness in [(design["np"], design["edge"], design["tp"]),
                                            (-design["ns"], design["gap"], design["ts"])]]
    require(window == {"schema": "wl.window.v1", "width_mm": design["width"],
                       "height_mm": design["height"], "path_mm": [design["length"], 0, 0],
                       "mesh_mm": design["mesh"], "layers": layers,
                       "secondary_offsets_mm": [0], "dab": op}
            and op == {"vin_v": design["vin"], "vout_v": design["vout"],
                       "frequency_hz": design["khz"] * 1000, "target_w": design["kw"] * 1000,
                       "peak_limit_a": design["limit"], "external_uh": 0, "resistance_mohm": 0},
            "DAB window or operating point differs from the desktop project")
    require((op["vin_v"], op["vout_v"], op["frequency_hz"], op["target_w"])
            == (800, 320, 50000, 100000), "expected the default 100 kW / 50 kHz case")

    # The standalone window path should produce the same point without the graph.
    ref = replay(engine, json.dumps(window).encode())
    for key in ("leakage_uh", "series_uh", "phase_deg", "peak_a", "rms_a", "pout_w", "ratio"):
        close(out[key], ref[key], f"DAB window CLI {key}")
    spectral = spectral_leakage(window)
    close(out["leakage_uh"], spectral, "DAB leakage against cosine series", rel=0.002)
    close(out["series_uh"], out["leakage_uh"], "DAB series inductance")
    close(out["resistance_mohm"], 0, "DAB resistance")
    ratio = design["np"] / design["ns"]
    close(out["ratio"], ratio, "DAB turns ratio")

    # Lossless SPS: d = phase / pi, P = V1 V2 d (1-d) / (2 f L).
    half = 5e5 / op["frequency_hz"]  # µs
    v1, v2, inductance = op["vin_v"], op["vout_v"] * ratio, out["series_uh"]
    power = op["target_w"]
    p = power * inductance / (v1 * v2 * half)
    d = 2 * p / (1 + math.sqrt(1 - 4 * p))
    close(out["phase_deg"], 180 * d, "DAB analytic phase")
    trace = out["trace"]
    close(trace[0][0], 0, "DAB start")
    close(trace[-1][0], 4 * half, "DAB two periods")
    for field, a, b in zip(CHANNELS["DAB"], trace[0][1:], trace[-1][1:]):
        close(a, b, f"DAB periodic closure {field}")
    jumps = []
    pin = pout = i2 = dc = 0.
    for a, b in zip(trace, trace[1:]):
        t, i, u, v = a
        dt = b[0] - t
        j = b[1]
        require(dt >= 0, "DAB times must be nondecreasing")
        if dt == 0:
            close(i, j, f"DAB current continuity at {t} µs")
            require(a[2:] != b[2:], "DAB duplicate timestamp without voltage step")
            jumps.append(t)
            continue
        mid = (t + dt / 2) / half
        require(a[2:] == b[2:], "DAB transition must be vertical")
        close(u, v1 if mid % 2 < 1 else -v1, f"primary voltage at {t} µs")
        close(v, v2 if (mid - d) % 2 < 1 else -v2, f"referred voltage at {t} µs")
        close(j - i, (u - v) * dt / inductance, f"DAB volt-seconds at {t} µs")
        # Exact interval moments of the piecewise linear primary current.
        charge = dt * (i + j) / 2
        dc += charge
        pin += charge * u
        pout += charge * v
        i2 += dt * (i*i + i*j + j*j) / 3
    require(len(jumps) == 8, "expected four bridge transitions per DAB period")
    for t, edge in zip(jumps, (n + offset for n in range(4) for offset in (d, 1))):
        close(t, edge * half, "DAB switch time")
    close(dc / (4 * half), 0, "DAB current DC offset")
    close(out["rms_a"], math.sqrt(i2 / (4 * half)), "DAB integrated RMS")
    peak = max(abs(s[1]) for s in trace)
    close(out["peak_a"], peak, "DAB peak")
    require(out["status"] == ("PEAK_LIMIT" if peak > op["peak_limit_a"] else "PASS"),
            "DAB current-limit status differs")
    for field, integral in (("pin_w", pin), ("pout_w", pout)):
        close(out[field], integral / (4 * half), f"DAB integrated {field}")
        close(out[field], power, f"DAB target {field}")
    print(f"DAB {len(trace)} rows, FEM {inductance:.6f} µH, cosine {spectral:.6f} µH, "
          f"{180*d:.6f}°, {out['rms_a']:.6f} A RMS, {out['pout_w']:.3f} W")


def check_rlc(case, out):
    graph = case["graph"]
    parts = graph["parts"]
    values = {p["kind"]: p["value"] for p in parts}
    require(len(parts) == 4 and graph["duration_us"] == 1000 and values == {
        "Source": 48, "Resistor": 400, "Inductor": 100, "Capacitor": 10,
    }, "expected the default RLC step")
    require(out["status"] == "TRANSIENT" and all(out[k] is None for k in
            ("leakage_uh", "ratio", "phase_deg", "pout_w", "pin_w")), "unexpected RLC fields")
    close(out["series_uh"], values["Inductor"], "RLC inductance")
    close(out["resistance_mohm"], values["Resistor"], "RLC resistance")
    volts, r = values["Source"], values["Resistor"] * 1e-3
    inductance, cap = values["Inductor"] * 1e-6, values["Capacitor"] * 1e-6
    alpha = r / (2 * inductance)
    omega = math.sqrt(1 / (inductance * cap) - alpha**2)
    trace = out["trace"]
    close(trace[0][0], 0, "RLC start")
    close(trace[-1][0], graph["duration_us"], "RLC duration")
    previous = -1.
    for time_us, current, vs, vc in trace:
        require(time_us > previous, "RLC times must be strictly increasing")
        previous = time_us
        t = time_us * 1e-6
        u = volts * math.exp(-alpha * t)
        sine = math.sin(omega * t)
        close(vs, volts, "RLC step source")
        close(current, u * sine / (inductance * omega), f"RLC current at {time_us} µs")
        close(vc, volts - u * (math.cos(omega * t) + alpha / omega * sine),
              f"RLC capacitor at {time_us} µs")
    peak_t = math.atan(omega / alpha) / omega
    peak = volts * math.sqrt(cap / inductance) * math.exp(-alpha * peak_t)
    close(out["peak_a"], peak, "RLC analytic peak")
    close(max(abs(s[1]) for s in trace), peak, "RLC sampled peak")
    # Integrate i²R via energy conservation, independent of solver quadrature.
    end, i, _, vc = trace[-1]
    heat = volts * cap * vc - (inductance * i**2 + cap * vc**2) / 2
    rms = math.sqrt(heat / (r * end * 1e-6))
    close(out["rms_a"], rms, "RLC energy-based RMS")
    print(f"RLC {len(trace)} rows, {peak:.6f} A peak, {rms:.6f} A RMS, {heat*1e3:.6f} mJ heat")


README = """# WattLattice circuit samples

Two synthetic simulations. Neither case has been validated against hardware.
Each .wlproj opens in WattLattice. Each -input.json is a wl-engine request.
The CSV rows reproduce the corresponding -results.json trace, in order.
Times are microseconds, current is in amperes, and both voltages are in volts.

* DAB uses a lossless single-phase-shift model and leakage from the 2D window
  FEM. Both bridge voltages are referred to the primary. Repeated timestamps
  mark the two sides of a switch event. The trace spans two identical periods.
* RLC uses a 48 V step into a 400 milliohm, 100 microhenry, 10 microfarad series
  circuit with zero initial energy. RMS covers the exported 1 ms interval.
  The voltage channels are the source and capacitor voltages.

These are two operating points. Rows within a trace are dependent samples.
Time steps may vary. Use time weighting for numerical integration.

Build wl-engine from the matching WattLattice checkout using
`cargo build --release --locked -p wl-studio --bin wl-engine`.
From the extracted directory, run
`python3 tools/check_circuit.py . --engine /path/to/target/release/wl-engine`.
On Windows use wl-engine.exe. The script checks graph and CSV consistency,
replays the engine, compares leakage with a cosine series (0.2% tolerance),
integrates DAB waveforms and checks the RLC response and energy balance.
"""


def bundle(folder, files):
    # Use the exact bytes checked above, even if another capture starts meanwhile.
    payload = {name: files[name] for name in FILES}
    payload["tools/check_circuit.py"] = Path(__file__).read_bytes()
    payload["README.md"] = README.encode()
    manifest = {
        "schema": "wl.circuit-samples.v1",
        "source": "simulation",
        "notes": ["Two synthetic examples only. No hardware validation."],
        "files": {name: {"sha256": hashlib.sha256(data).hexdigest(),
                         **({"rows": len(data.splitlines()) - 1} if name.endswith(".csv") else {})}
                  for name, data in payload.items()},
    }
    dest = folder / "WattLattice-circuit-data.zip"
    with zipfile.ZipFile(dest, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("manifest.json", json.dumps(manifest, indent=2) + "\n")
        for name, data in payload.items():
            archive.writestr(name, data)
    print(dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--engine", type=Path, default=ENGINE, help="path to built wl-engine")
    parser.add_argument("--bundle", action="store_true", help="package the verified samples")
    args = parser.parse_args()
    if not args.engine.is_file():
        parser.error(f"missing {args.engine}, build with cargo build --release --locked "
                     "-p wl-studio --bin wl-engine")
    engine = args.engine.resolve()
    files = {}
    for name in FILES:
        path = args.folder / name
        require(path.is_file() and not path.is_symlink(), f"expected regular file {path}")
        files[name] = path.read_bytes()
    design, case, out = check_exports(files, "DAB", engine)
    check_dab(design, case, out, engine)
    _, step, result = check_exports(files, "RLC", engine)
    check_rlc(step, result)
    if args.bundle:
        bundle(args.folder, files)


if __name__ == "__main__":
    main()
