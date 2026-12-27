"""Verify four switched WattLattice exports offline, replay them, and optionally bundle."""
import argparse
import csv
import hashlib
import io
import json
import math
from pathlib import Path
import zipfile

from check_circuit import ENGINE, close, replay, require, spectral_leakage


# Input V, PWM kHz, duty %, dead time ns, cycles, high/low counts, probe labels.
CASES = {
    "buck": (48, 100, 50, 0, 40, (1, 0), ("L1", "V1", "C1")),
    "boost": (24, 100, 40, 0, 60, (1, 0), ("L1", "V1", "C1")),
    "inverter": (400, 20, 50, 500, 6, (2, 2), ("L1", "L1", "R1")),
    "llc": (400, 100, 50, 100, 20, (1, 1), ("L1", "T1", "C2")),
}
HEADER = ["schema", "source", "mode", "status", "time_us", "current_a", "voltage1_v", "voltage2_v"]
FILES = [f"circuit-{name}{suffix}" for name in CASES
         for suffix in (".wlproj", "-input.json", "-results.json", ".csv")]


def check_exports(files, name, engine):
    prefix = f"circuit-{name}"
    project = json.loads(files[prefix + ".wlproj"])
    raw = files[prefix + "-input.json"]
    case = json.loads(raw)
    out = json.loads(files[prefix + "-results.json"])
    require(project["schema"] == "wl.desktop.v1" and project["circuit_mode"] is True
            and case["schema"] == "wl.circuit.v1" and case["graph"] == project["circuit"],
            f"{name} project and engine input disagree")
    require(out["schema"] == "wl.circuit-results.v1" and out["mode"] == "MNA"
            and out["status"] == "TRANSIENT" and out["source"] == "simulation",
            f"{name} unexpected results metadata")
    cli = replay(engine, raw)
    require(cli.keys() == out.keys(), f"{name} result fields differ from engine")
    for key, ref in cli.items():
        if key == "trace":
            continue
        if type(ref) in (int, float):
            close(out[key], ref, f"{name} CLI {key}")
        else:
            require(out[key] == ref, f"{name} CLI {key} differs")

    rows = csv.reader(io.StringIO(files[prefix + ".csv"].decode("utf-8")), strict=True)
    require(next(rows, None) == HEADER, f"{name} unexpected waveform columns")
    require(len(cli["trace"]) == len(out["trace"]) > 1, f"{name} sample count differs")
    metadata = ["wl.circuit-waveforms.v1", "simulation", "MNA", "TRANSIENT"]
    for i, (sample, expected) in enumerate(zip(out["trace"], cli["trace"]), 2):
        row = next(rows, [])
        require(len(row) == 8 and row[:4] == metadata and len(sample) == len(expected) == 4,
                f"{name} missing or invalid row {i}")
        for field, cell, value, ref in zip(HEADER[4:], row[4:], sample, expected):
            close(value, ref, f"{name} engine row {i} {field}")
            close(float(cell), value, f"{name} CSV row {i} {field}")
    require(next(rows, None) is None, f"{name} extra waveform rows")
    return project["design"], case, out


def verify_case(name, design, case, out):
    vin, khz, duty, dead_ns, periods, counts, labels = CASES[name]
    graph = case["graph"]
    pwm = graph["pwm"]
    parts = graph["parts"]
    switches = [p for p in parts if p["kind"] in ("Mosfet", "Igbt")]
    require(pwm["enabled"] and (pwm["frequency_khz"], pwm["duty_pct"], pwm["dead_ns"])
            == (khz, duty, dead_ns), f"{name} PWM settings differ")
    require([p["value"] for p in parts if p["kind"] == "Source"] == [vin],
            f"{name} supply differs")
    kind = "Igbt" if name == "inverter" else "Mosfet"
    require(all(p["kind"] == kind and p["phase_deg"] == 0 for p in switches)
            and tuple(sum(p["gate"] == level for p in switches) for level in ("High", "Low"))
            == counts, f"{name} unexpected switches or gate modes")
    require(out["channels"] == [f"{labels[0]} 电流", f"{labels[1]} 电压", f"{labels[2]} 电压"],
            f"{name} unexpected probe identities")
    probes = [next(p for p in parts if p["id"] == pwm[channel])
              for channel in ("current", "voltage1", "voltage2")]
    require(all(p["kind"] == {"L": "Inductor", "V": "Source", "R": "Resistor",
                              "T": "Transformer", "C": "Capacitor"}[label[0]]
                for p, label in zip(probes, labels)), f"{name} unexpected probe types")
    period = 1000 / khz  # microseconds
    duration = periods * period
    trace = out["trace"]
    close(graph["duration_us"], duration, f"{name} configured duration")
    close(trace[0][0], 0, f"{name} start")
    close(trace[-1][0], duration, f"{name} end")
    close(trace[0][1], 0, f"{name} zero-state inductor")
    peak = max(abs(s[1]) for s in trace)
    close(out["peak_a"], peak, f"{name} peak current")
    require(peak > 0, f"{name} no observed current")

    # The transient solver integrates i² from internal SDIRK stages. This
    # independent estimate uses only piecewise-linear exported samples.
    i2 = 0.
    edges = []
    steps = 0
    for a, b in zip(trace, trace[1:]):
        dt = b[0] - a[0]
        require(0 <= dt <= period / pwm["steps_per_period"] + 1e-9,
                f"{name} invalid interval at {a[0]} µs")
        if dt == 0:
            close(b[1], a[1], f"{name} inductor continuity at {a[0]} µs", rel=1e-7)
            if a[0] < duration - 1e-8:
                edges.append(a[0])
        else:
            steps += 1
            i2 += dt * (a[1]**2 + a[1]*b[1] + b[1]**2) / 3
    require(steps == out["steps"], f"{name} time step count differs")
    close(out["rms_a"], math.sqrt(i2 / duration), f"{name} waveform RMS", rel=0.005)
    offsets = [0., period * duty / 100]
    if counts[1]:
        dead = dead_ns * 1e-3
        offsets.extend((dead, period * duty / 100 + dead))
    expected = [n*period + offset for n in range(periods) for offset in sorted(offsets)
                if n or offset]
    require(len(edges) == len(expected), f"{name} missing or extra PWM discontinuities")
    for time, ref in zip(edges, expected):
        close(time, ref, f"{name} PWM edge")

    if name in ("buck", "boost"):
        for t, _, v, _ in trace:
            close(v, vin, f"{name} supply at {t} µs")
        # Startup and conduction losses shift the final period from the
        # ideal continuous-conduction gain. This is a coarse sanity check.
        ideal = vin * duty/100 if name == "buck" else vin / (1 - duty/100)
        area = sum((b[0] - a[0]) * (a[3] + b[3]) / 2 for a, b in zip(trace, trace[1:])
                   if a[0] >= duration - period - 1e-9)
        close(area / period, ideal, f"{name} last-period output voltage", rel=0.1)
    elif name == "inverter":
        inductance = probes[0]["value"]  # microhenries, time in microseconds
        resistance = probes[2]["value"] * 1e-3
        require(min(s[1] for s in trace) < 0 < max(s[1] for s in trace),
                "inverter current must alternate")
        for t, i, _, v in trace:
            close(v, i * resistance, f"inverter resistor at {t} µs", rel=1e-7)
        error = sum(abs((b[1] - a[1]) * inductance - (b[0] - a[0]) * (a[2] + b[2]) / 2)
                    for a, b in zip(trace, trace[1:]))
        require(error < 0.005 * duration * vin, "inverter inductor volt-seconds differ")
    else:
        close(out["ratio"], design["np"]/design["ns"], "LLC turns ratio")
        close(out["leakage_uh"], spectral_leakage(case["window"]),
              "LLC leakage vs. cosine series", rel=0.002)
        require(min(s[1] for s in trace) < 0 < max(s[1] for s in trace) and trace[-1][3] > 0,
                "LLC expected alternating tank current and positive rectified output")
    print(f"{name}: {len(trace)} rows, {steps} steps, peak {peak:.6g} A, RMS {out['rms_a']:.6g} A")


README = """# WattLattice switched converter examples

Four synthetic, zero-state startup transients. These operating points have no
hardware validation. Time samples from a run are correlated. Keep complete runs
together when splitting data.

Each .wlproj opens in WattLattice Studio. The -input.json file is an engine
request. The -results.json trace and CSV have the same ordered samples.
Times are in microseconds. Probe directions follow port 0 to port 1.

| Case | Current (A) | Voltage 1 (V) | Voltage 2 (V) |
| --- | --- | --- | --- |
| Buck | L1 | V1 supply | C1 output |
| Boost | L1 | V1 supply | C1 output |
| Inverter | L1 | L1 | R1 |
| LLC | L1 resonant | T1 primary | C2 output |

The solver aligns steps with PWM edges. Equal timestamps record values before
and after a switching event. Use time weighting when integrating. The solver
uses internal stages for RMS, so integrating sampled current can differ slightly.
The transformer model uses project turns and leakage from the 2D window model.

Build the matching engine with
`cargo build --release --locked -p wl-studio --bin wl-engine`.
From this extracted directory run
`python3 tools/check_switched.py . --engine /path/to/target/release/wl-engine`.
On Windows use wl-engine.exe. Checks include engine replay, file consistency,
PWM timing, RMS, voltage gain sanity checks, inverter voltage and current
relations, and LLC leakage against a cosine-series solution.
"""


def bundle(folder, files):
    payload = dict(files)
    for script in ("check_circuit.py", "check_switched.py"):
        payload["tools/" + script] = Path(__file__).with_name(script).read_bytes()
    payload["README.md"] = README.encode()
    manifest = {
        "schema": "wl.switched-samples.v1",
        "source": "simulation",
        "notes": ["Four synthetic startup examples. No hardware validation."],
        "cases": {case: {"current_a": labels[0], "voltage1_v": labels[1],
                         "voltage2_v": labels[2]} for case, (*_, labels) in CASES.items()},
        "files": {name: {"sha256": hashlib.sha256(data).hexdigest(),
                         **({"rows": len(data.splitlines()) - 1} if name.endswith(".csv") else {})}
                  for name, data in payload.items()},
    }
    dest = folder / "WattLattice-switched-data.zip"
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
    files = {}
    for name in FILES:
        path = args.folder / name
        require(path.is_file() and not path.is_symlink(), f"expected regular file {path}")
        files[name] = path.read_bytes()
    for name in CASES:
        verify_case(name, *check_exports(files, name, args.engine.resolve()))
    if args.bundle:
        bundle(args.folder, files)


if __name__ == "__main__":
    main()
