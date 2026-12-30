#!/usr/bin/env python3
"""Check the 50 kW SST simulation against circuit laws and the desktop CSV."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess

from check_circuit import ENGINE, ROOT, close, require
from check_dab_sweep import independent_point


CASE = ROOT / "fixtures/sst/v1/case.json"


def run(engine, case):
    return json.loads(subprocess.check_output(
        [engine], input=json.dumps(case).encode(), timeout=60))


def stored(p, row):
    """Joules in the line inductor and the two DC links at a sample boundary."""
    return 0.5 * (p["grid_l_mh"] * 1e-3 * row["grid_a"]**2
                  + p["link_uf"] * 1e-6 * row["link_v"]**2
                  + p["output_uf"] * 1e-6 * row["output_v"]**2)


def check_grid(p, prev, row, dt, index):
    """Integrate KVL over one DAB period, reconstructing unipolar PWM independently."""
    # In these fixtures every front-end carrier spans an integer number of
    # DAB periods. Each carrier has two pulses, centered at 1/4 and 3/4.
    period = round(p["dab_khz"] / p["afe_khz"])
    t = (index - 1) % period
    duty = row["afe_modulation"]
    require(abs(duty) <= 1., "out-of-range AFE modulation")
    half = abs(duty) * period / 4
    overlap = sum(max(0., min(t + 1, c + half) - max(t, c - half))
                  for c in (0.25 * period, 0.75 * period))
    bridge = math.copysign(overlap, duty) * (prev["link_v"] + row["link_v"]) / 2
    vg = (prev["grid_v"] + row["grid_v"]) / 2
    i = (prev["grid_a"] + row["grid_a"]) / 2
    di = (vg - bridge - p["grid_r_ohm"] * i) * dt / p["grid_l_mh"]
    # The CSV omits in-cycle switch events. A 9 V uncertainty on the
    # pulse-weighted bus voltage produces 30 mA over 10 µs with 3 mH.
    require(abs(row["grid_a"] - prev["grid_a"] - di) < 0.03, f"AFE KVL at {index}")


def check_dab(p, prev, row, index):
    # The two square-wave responses are superposed in high-precision decimal
    # arithmetic. The input voltages are those at the *start* of the interval.
    params = dict(ratio=p["ratio"], series_uh=p["series_uh"],
                  resistance_mohm=p["series_mohm"])
    buses = dict(vin_v=prev["link_v"], vout_v=prev["output_v"], frequency_khz=p["dab_khz"])
    ref = independent_point(params, buses, row["phase_deg"])
    for key, expected in (("dab_peak_a", ref["peak_a"]), ("dab_rms_a", ref["rms_a"]),
                          ("dab_input_kw", ref["pin_w"] / 1000), ("dab_kw", ref["pout_w"] / 1000)):
        close(row[key], expected, f"{key} at {index}", rel=1e-8)


def check_cycles(p, rows, summary):
    freq = p["dab_khz"]
    dt = 1 / freq  # kW ms = J
    n_step = round(p["step_ms"] * freq)
    require(len(rows) == round(p["duration_ms"] * freq) + 1, "incomplete SST trace")
    close(rows[0]["link_v"], p["link_ref_v"], "initial DC link")
    close(rows[0]["output_v"], p["output_ref_v"], "initial output")
    close(rows[0]["time_ms"], 0., "initial time")
    cout = p["output_uf"] * 1e-6
    work = []
    for k, (prev, row) in enumerate(zip(rows, rows[1:]), 1):
        require(all(math.isfinite(v) for v in row.values()), f"non-finite sample at {k}")
        close(row["time_ms"], k * dt, "time")
        theta = math.tau * p["grid_hz"] * k * dt * 1e-3
        close(row["grid_v"], math.sqrt(2) * p["grid_rms_v"] * math.sin(theta), "AC source")
        check_grid(p, prev, row, dt, k)
        if k % 157 == 1 or abs(k - n_step) <= 2:
            check_dab(p, prev, row, k)
        series_kw = p["series_mohm"] * row["dab_rms_a"]**2 * 1e-6
        close(row["dab_input_kw"] - row["dab_kw"], series_kw, "DAB series loss")
        # Solve dE/dt = P_DAB - 2G E/C analytically over the entire cycle.
        # The resistance changes at an exact cycle boundary in these cases.
        load_kw = p["load_kw"] if k <= n_step else p["step_kw"]
        g = 1000 * load_kw / p["output_ref_v"]**2
        equilibrium = 1000 * row["dab_kw"] / g
        v2 = equilibrium + (prev["output_v"]**2 - equilibrium) * math.exp(-2 * g * dt * 1e-3 / cout)
        close(row["output_v"], math.sqrt(v2), f"resistive output at {k}")
        delta = 0.5 * cout * (row["output_v"]**2 - prev["output_v"]**2)
        close(delta, dt * (row["dab_kw"] - row["load_kw"]), f"output energy at {k}")
        net = dt * (row["grid_kw"] - row["loss_kw"] - row["load_kw"])
        close(stored(p, row) - stored(p, prev), net, f"cell energy at {k}")
        work.append(net)
    residual = math.fsum(work) - (stored(p, rows[-1]) - stored(p, rows[0]))
    require(abs(residual) < 1e-6 and abs(summary["energy_error_j"] - residual) < 1e-6,
            f"whole-record imbalance {residual} J")


def check_steady(p, rows, s):
    n = round(1000 * p["dab_khz"] / p["grid_hz"])
    last = rows[-n:]

    def mean(key):
        return math.fsum(r[key] for r in last) / n

    for name in ("grid_kw", "load_kw", "dab_kw"):
        close(s[name], mean(name), "last grid period " + name)
    close(s["losses_kw"], mean("loss_kw"), "last grid period series losses")
    close(s["dab_peak_a"], max(r["dab_peak_a"] for r in last), "DAB peak")
    # Samples miss the exact PWM edges. Allow 1% RMS error in the sampled
    # current and 0.1% in mean bus voltages relative to event-integrated values.
    grid_i2 = math.fsum(r["grid_a"]**2 for r in last) / n
    dab_i2 = math.fsum(r["dab_rms_a"]**2 for r in last) / n
    close(s["grid_rms_a"], math.sqrt(grid_i2), "line current", rel=0.01)
    losses = p["grid_r_ohm"] * grid_i2 * 1e-3 + p["series_mohm"] * dab_i2 * 1e-6
    close(s["losses_kw"], losses, "sampled resistive losses", rel=0.02)
    sampled_kw = math.fsum(r["grid_v"] * r["grid_a"] for r in last) / n * 1e-3
    close(s["grid_kw"], sampled_kw, "sampled AC power", rel=0.001)
    pf = 1000 * s["grid_kw"] / (p["grid_rms_v"] * s["grid_rms_a"])
    close(s["power_factor"], pf, "power factor", rel=1e-4)
    require(0.96 < pf <= 1.0001, f"unexpected PF {pf}")
    for side in ("link", "output"):
        avg = mean(side + "_v")
        close(s[side + "_mean_v"], avg, side + " mean", rel=0.001)
        close(avg, p[side + "_ref_v"], side + " regulation", rel=0.02)
        for key, fn in (("min", min), ("max", max)):
            extreme = fn(r[side + "_v"] for r in last)
            close(s[f"{side}_{key}_v"], extreme, side + " " + key, rel=0.001)
    close(s["load_kw"], p["step_kw"], "settled load", rel=0.02)
    # With sinusoidal unity-PF input and near-constant DAB power, the
    # voltage ripple is nonlinear but the stored energy is nearly sinusoidal.
    # E_link ≈ E0 - P/(2ω) sin(2ωt). Allow 10% for tracking and series losses.
    omega = math.tau * p["grid_hz"]
    ripple_j = -p["link_uf"] * 1e-6 * math.fsum(
        r["link_v"]**2 * math.sin(2 * omega * r["time_ms"] * 1e-3) for r in last) / n
    expected_j = 1000 * mean("grid_kw") / (2 * omega)
    close(ripple_j, expected_j, "twice-line capacitor energy amplitude", rel=0.10)
    return ripple_j


def check_csv(path, samples):
    with path.open(encoding="utf-8-sig", newline="") as file:
        reader = csv.DictReader(file, strict=True)
        require(sorted(reader.fieldnames or []) == sorted(samples[0]), "incorrect CSV columns")
        for i, (row, sample) in enumerate(zip(reader, samples, strict=True), 2):
            require(None not in row, f"extra fields at CSV row {i}")
            for name, expected in sample.items():
                text = row[name]
                same = (text == str(expected).lower() if isinstance(expected, bool) else
                        abs(float(text) - expected) <= 1e-10 + 1e-9 * abs(expected))
                require(same, f"CSV row {i}, {name} differs from wl-engine")


def verify(engine, csv_path):
    base = json.loads(CASE.read_bytes())
    k = round(base["step_ms"] * base["dab_khz"])
    before, swing = None, None
    for label, case in (("step", base), ("no step", dict(base, step_kw=base["load_kw"])),
                        ("alternate buses", dict(base, grid_rms_v=1000., link_ref_v=2200.)),
                        ("double link C", dict(base, link_uf=2 * base["link_uf"]))):
        out = run(engine, case)
        require(out.get("schema") == "wl.sst-results.v1" and out["source"] == "simulation",
                out.get("error", "unexpected SST response"))
        rows, summary = out["samples"], out["summary"]
        check_cycles(case, rows, summary)
        ripple = check_steady(case, rows, summary)
        span = summary["link_max_v"] - summary["link_min_v"]
        if label == "step":
            before, swing = rows[:k + 1], span
            if csv_path:
                check_csv(csv_path, rows)
                print(f"Desktop CSV verified | {len(rows)} samples, {len(rows[0])} fields")
        elif label == "no step":
            require(rows[:k + 1] == before, "future load affected pre-step samples")
        elif label == "double link C":
            # For nearly constant mean link voltage and the same 2f energy,
            # the peak-to-peak voltage varies approximately as 1/C.
            close(span, swing / 2, "link capacitance sensitivity", rel=0.05)
        # A positive step must cause a transient droop before the regulator
        # restores output voltage. A fixed voltage source would fail this test.
        low, when = min((r["output_v"], r["time_ms"]) for r in rows[k:])
        if case["step_kw"] > case["load_kw"]:
            require(low < rows[k]["output_v"] - 1 and low < summary["output_mean_v"] - 1,
                    "missing load-step droop or recovery")
        print(f"{label} | {summary['load_kw']:.3f} kW, PF {summary['power_factor']:.4f}, "
              f"2f energy {ripple:.2f} J, link {span:.2f} V p-p, "
              f"output minimum {low:.2f} V at {when:.2f} ms")
    for change in (dict(grid_l_mh=0), dict(link_ref_v=1000), dict(step_ms=-1), dict(typo=1)):
        require("error" in run(engine, dict(base, **change)), f"accepted invalid input {change}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--csv", type=Path, help="desktop CSV from the default SST case")
    args = parser.parse_args()
    try:
        verify(args.engine.resolve(), args.csv)
    except (OSError, ValueError, ArithmeticError, KeyError, TypeError, csv.Error,
            subprocess.SubprocessError) as exc:
        parser.exit(1, f"SST check failed: {exc}\n")
