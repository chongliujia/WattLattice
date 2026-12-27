"""Read-only replay of the desktop --walkthrough artifacts. No GUI required."""

import argparse
from copy import deepcopy
import json
import math
from pathlib import Path

from check_circuit import ENGINE, check_dab, check_exports, close, replay, require, spectral_leakage


def run(engine, case):
    return replay(engine, json.dumps(case, allow_nan=False).encode())


def manual_point(case, out):
    """Independent lossless single-phase-shift moments for the two linear ramps."""
    window = case["window"]
    op = window["dab"]
    gap = window["layers"][1]["gap_before_mm"]
    inductance = out["leakage_uh"]
    close(inductance, spectral_leakage(window), "cosine-series leakage", rel=0.002)
    close(out["series_uh"], inductance, "no external series inductance")
    close(out["resistance_mohm"], 0, "no external series resistance")
    close(out["phase_deg"], 45., "manual phase")
    half = 5e5 / op["frequency_hz"]  # µs
    v1, v2 = op["vin_v"], op["vout_v"] * out["ratio"]
    d = 45. / 180.
    scale = half / inductance
    i0 = -0.5 * scale * (v1 - v2 + 2 * d * v2)
    i1 = i0 + scale * (v1 + v2) * d
    peak = max(abs(i0), abs(i1))
    rms = math.sqrt((i0*i0 + i1*i1 + (2*d - 1)*i0*i1) / 3)
    power = v1 * v2 * scale * d * (1 - d)
    close(out["peak_a"], peak, "SPS peak")
    close(out["rms_a"], rms, "SPS RMS")
    close(out["pout_w"], power, "SPS output power")
    close(out["pin_w"], power, "SPS input power")
    require(out["status"] == ("PEAK_LIMIT" if peak > op["peak_limit_a"] else "PASS"),
            "DAB peak-limit classification differs")
    print(f"DAB 45° | {gap:g} mm | {inductance:.6f} µH | {power/1000:.3f} kW | "
          f"{peak:.3f} A peak | {out['status']}")


def verify_dab(folder, engine):
    # Reuse the strict CSV/JSON and engine comparison from the template checks.
    files = {"circuit-dab.wlproj": (folder / "隔离电源验证.wlproj").read_bytes()}
    for original, suffix in (("circuit-input.json", "-input.json"),
                             ("circuit-results.json", "-results.json"),
                             ("circuit-waveforms.csv", ".csv")):
        files["circuit-dab" + suffix] = (folder / original).read_bytes()
    design, case, saved = check_exports(files, "DAB", engine)
    graph = case["graph"]
    require(graph["manual_phase"] and graph["phase_deg"] == 45
            and design["gap"] == 1.5 and design["limit"] == 260,
            "expected the saved 45° / 1.5 mm / 260 A project")

    # The file preserves the manually shifted point. Derive two separate runs
    # without modifying its data: the initial reference and widened spacing.
    reference = deepcopy(case)
    reference["graph"]["manual_phase"] = False
    base = run(engine, reference)
    check_dab(design, reference, base, engine)
    require(base["status"] == "PASS", "100 kW reference should meet the peak constraint")
    print(f"Reference | 100 kW | {base['peak_a']:.3f} A peak | {base['status']}")
    print(f"Recorded DAB export | {len(saved['trace'])} CSV and JSON rows matched wl-engine")
    manual_point(case, saved)
    changed = deepcopy(case)
    changed["window"]["layers"][1]["gap_before_mm"] = 2.5
    widened = run(engine, changed)
    manual_point(changed, widened)
    require(saved["status"] == "PEAK_LIMIT" and widened["status"] == "PASS"
            and widened["leakage_uh"] > saved["leakage_uh"]
            and widened["pout_w"] < base["pout_w"] < saved["pout_w"],
            "expected lower power and lower current after widening at fixed phase")
    # Compare at equal power as well. Changing leakage also changes the
    # phase required to meet the original target.
    changed["graph"]["manual_phase"] = False
    regulated = run(engine, changed)
    pair = json.loads((folder / "同功率对比.wlproj").read_bytes())
    require(pair["view"] == "Compare" and not pair["overview"]
            and not pair["ac_mode"] and not pair["circuit_mode"]
            and pair["reference"] == design and pair["design"] == dict(design, gap=2.5)
            and pair["circuit"] == changed["graph"], "comparison project differs from replay")
    check_dab(pair["design"], changed, regulated, engine)
    require(regulated["peak_a"] < base["peak_a"] and regulated["rms_a"] > base["rms_a"],
            "fixed-power current tradeoff changed")
    require(regulated["status"] == "PASS" and regulated["phase_deg"] > 45,
            "expected increased phase at fixed target power")
    print(f"2.5 mm | 100 kW | {regulated['peak_a']:.3f} A peak | "
          f"{design['limit'] - regulated['peak_a']:.3f} A margin")
    return case["window"], design


def last_period(out, graph):
    """Simpson integration of linear trace segments and their squared currents."""
    trace = out["trace"]
    require(out["mode"] == "MNA" and out["status"] == "TRANSIENT"
            and out["channels"] == ["L1 电流", "V1 电压", "C1 电压"],
            "expected a transient with the Buck template probes")
    t_end = graph["duration_us"]
    period = 1000 / graph["pwm"]["frequency_khz"]
    start = t_end - period
    close(trace[-1][0], t_end, "Buck end time")
    close(trace[0][0], 0., "Buck start time")
    close(trace[0][1], 0., "Buck initial current")
    close(out["peak_a"], max(abs(r[1]) for r in trace), "Buck peak")
    times, energies, areas, volts = [], [], [], []
    for a, b in zip(trace, trace[1:]):
        dt = b[0] - a[0]
        require(dt >= 0, "Buck timestamps out of order")
        if dt == 0 or b[0] <= start + 1e-9:
            continue
        left = max(a[0], start)
        weight = (b[0] - left) / dt
        i, v = (b[k] + weight * (a[k] - b[k]) for k in (1, 3))
        span = b[0] - left
        times.append(span)
        energies.append(span * (i**2 + 4*((i+b[1])/2)**2 + b[1]**2) / 6)
        areas.append(span * (v + b[3]) / 2)
        volts.extend((v, b[3]))
    close(math.fsum(times), period, "Buck trailing period coverage")
    return math.sqrt(math.fsum(energies)/period), math.fsum(areas)/period, max(volts)-min(volts)


def verify_buck(folder, engine, window, design):
    project = json.loads((folder / "降压电源验证.wlproj").read_bytes())
    copy = json.loads((folder / "降压电源验证 - 副本.wlproj").read_bytes())
    require(project["schema"] == "wl.desktop.v1" and project["circuit_mode"]
            and not project["overview"] and project["design"] == design,
            "expected Buck project saved from circuit workspace")
    require(copy == dict(project, overview=True, circuit_mode=False),
            "Save As must preserve all project parameters and reopen on the overview")
    graph = project["circuit"]
    pwm = graph["pwm"]
    values = {p["kind"]: p["value"] for p in graph["parts"] if p["kind"] != "Junction"}
    require(pwm["enabled"] and (pwm["duty_pct"], pwm["frequency_khz"], pwm["dead_ns"],
            pwm["steps_per_period"], graph["duration_us"]) == (40, 100, 0, 200, 400)
            and values == {"Source": 48, "Inductor": 47, "Resistor": 4000,
                           "Capacitor": 10, "Mosfet": 12, "Diode": 0.7},
            "wrong Buck circuit, duty, timebase or component values")
    # Buck has no transformer. Its 48 V source and 100 kHz PWM are in the graph.
    case = {"schema": "wl.circuit.v1", "graph": graph, "window": window}
    out = run(engine, case)
    rms, mean, pp = last_period(out, graph)
    fine = deepcopy(case)
    fine["graph"]["pwm"]["steps_per_period"] *= 2
    refined = last_period(run(engine, fine), fine["graph"])
    for k, a, b in zip(("RMS", "mean", "p-p"), (rms, mean, pp), refined):
        close(a, b, "Buck step refinement " + k, rel=0.001)
    close(mean, values["Source"] * pwm["duty_pct"] / 100, "Buck gain sanity check", rel=0.1)
    print(f"Buck 40% | 0–400 µs RMS {out['rms_a']:.6f} A | 390–400 µs RMS {rms:.6f} A, "
          f"C1 mean {mean:.6f} V, p-p {pp:.6f} V, end {out['trace'][-1][3]:.6f} V | "
          "200→400 steps/period checked")
    print("Verified saved projects, copy and DAB waveform exports. "
          "Simulation only. A trailing period does not establish steady state.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--engine", type=Path, default=ENGINE)
    args = parser.parse_args()
    if not args.engine.is_file():
        parser.error("build wl-engine using cargo build --release --locked -p wl-studio --bin wl-engine")
    engine = args.engine.resolve()
    window, design = verify_dab(args.folder, engine)
    verify_buck(args.folder, engine, window, design)


if __name__ == "__main__":
    main()
