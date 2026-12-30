#!/usr/bin/env python3
"""Audit the 12-switch cell, event windows, foil spectra and native exports."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess

from check_circuit import ENGINE, ROOT, close, require
from check_sst import check_csv, run, stored

CASES = ROOT / 'fixtures/sst/v1'


def result(engine, p):
    data = run(engine, p)
    require(data.get("source") == "simulation", data.get("error", "missing simulation label"))
    return data


def audit_energy(case, out):
    """Rebuild stored energy from four independent boundary states at every cycle."""
    samples = out["samples"]
    primary = out["switching"]["primary_a"]
    require(len(samples) == len(primary) == 16001, "incomplete history")
    initial = prev = stored(case, samples[0]) + 0.5e-6 * case["series_uh"] * primary[0]**2
    net = []
    for k, (state, ip) in enumerate(zip(samples[1:], primary[1:], strict=True), 1):
        close(state["time_ms"], k / case["dab_khz"], "event clock")
        store = stored(case, state) + 0.5e-6 * case["series_uh"] * ip**2
        work = (state["grid_kw"] - state["load_kw"] - state["loss_kw"]) / case["dab_khz"]
        require(abs(store - prev - work) < 1e-7, f"stored energy mismatch at {k}")
        require(abs(ip) <= state["dab_peak_a"] + 1e-8, f"missing endpoint at {k}")
        net.append(work)
        prev = store
    residual = math.fsum(net) - (prev - initial)
    require(abs(residual) < 1e-6, f"cell energy mismatch {residual} J")
    close(out["summary"]["energy_error_j"], residual, "residual")
    devices = out["switching"]["devices"]
    require(len(devices) == 12, "expected Q1-Q12")
    for q, device in enumerate(devices, 1):
        require(min(device["peak_a"], device["rms_a"], device["blocking_v"],
                    device["conduction_j"], device["turn_ons"], device["turn_offs"]) > 0,
                f"inactive Q{q}")
    return max(range(1, len(samples)), key=lambda i: samples[i]["dab_peak_a"])


def audit_events(case, out, events):
    """Check gate interlock and compare switched port volt-seconds to both inductors."""
    dead = case["switching"]["dead_ns"] / 1000
    last_off = [None] * 6
    old = None
    pulses = diodes = 0
    for row in events:
        t = row["record_us"]
        g, d = row["gates"], row["diodes"]
        diodes |= d
        require(not (g & d) and 0 <= (g | d) < 4096, "invalid device masks")
        for leg in range(6):
            mask = 3 << (leg * 2)
            require(((g | d) & mask) != mask, f"cross conduction on leg {leg} at {t}")
            if old is None:
                continue
            if old["gates"] & mask and not g & mask:
                last_off[leg] = t
            if g & mask and not old["gates"] & mask and last_off[leg] is not None:
                require(t - last_off[leg] >= dead - 1e-7, f"missing dead time on leg {leg}")
                pulses += 1
        k = row["cycle"]
        if row["time_us"] == 0.:
            close(row["primary_a"], out["switching"]["primary_a"][k-1], "T1 boundary")
        if old is not None:
            dt = (t - old["record_us"]) * 1e-6
            require(dt >= 0, "out of order timestamps")
            if dt <= 1e-14:
                for key in ("grid_a", "primary_a", "output_v", "link_v"):
                    close(row[key], old[key], key)
            else:
                def mid(key):
                    return (old[key] + row[key]) / 2
                ac = math.sqrt(2) * case["grid_rms_v"] * math.sin(
                    math.tau * case["grid_hz"] * mid("record_us") * 1e-6)
                di = (ac - mid("afe_v") - case["grid_r_ohm"] * mid("grid_a")) * dt / (case["grid_l_mh"] * 1e-3)
                dip = (mid("primary_v") - case["ratio"] * mid("secondary_v")
                       - 1e-3 * case["series_mohm"] * mid("primary_a")) * dt / (case["series_uh"] * 1e-6)
                require(abs(row["grid_a"] - old["grid_a"] - di) < 1e-6, f"line KVL at {t}")
                require(abs(row["primary_a"] - old["primary_a"] - dip) < 1e-6, f"T1 KVL at {t}")
        old = row
    require(pulses >= 8 and diodes, "incomplete commutation history")


def probe_field(engine, project, k):
    d = project["design"]
    layers = [dict(turns=n, gap_before_mm=gap, thickness_mm=thick, height_mm=d["coil"],
                   bottom_mm=(d["height"] - d["coil"]) / 2)
              for n, gap, thick in [(d["np"], d["edge"], d["tp"]), (-d["ns"], d["gap"], d["ts"])]]
    window = dict(schema="wl.window.v1", width_mm=d["width"], height_mm=d["height"],
                  path_mm=[d["length"], 0, 0], mesh_mm=d["mesh"], layers=layers, secondary_offsets_mm=[0],
                  dab=dict(vin_v=d["vin"], vout_v=d["vout"], frequency_hz=d["khz"]*1000,
                           target_w=d["kw"]*1000, peak_limit_a=d["limit"], external_uh=0, resistance_mohm=0))
    request = dict(schema="wl.sst-field.v1", input=project["sst"], cycle=k,
                   window=window, settings=project["ac"])
    field = result(engine, request)
    require(field["schema"] == "wl.sst-field-results.v1", "field schema")
    close(sum(field["turn_loss_w"]), field["loss_w"], "field turn sum")
    close(field["primary_w"] + field["secondary_w"], field["loss_w"], "field winding sum")
    close(field["dc_w"] + sum(h["loss_w"] for h in field["harmonics"]), field["loss_w"], "field harmonic sum")
    require(len(field["turn_loss_w"]) == d["np"] + d["ns"], "wrong turn count")
    return request, field


def read_rows(path):
    with path.open(encoding="utf-8-sig", newline="") as file:
        return list(csv.DictReader(file, strict=True))


def audit_exports(folder, out, events, field):
    check_csv(folder / "sst-waveforms.csv", [
        dict(row, primary_end_a=ip)
        for row, ip in zip(out["samples"], out["switching"]["primary_a"], strict=True)
    ])
    for row, event in zip(read_rows(folder / "sst-edges.csv"), events, strict=True):
        for key, value in event.items():
            close(float(row["cycle_us" if key == "time_us" else key]), value, key)
        for mask in ("gates", "diodes"):
            bits = sum(int(row[f"q{q}_{mask[:-1]}"]) << (q-1) for q in range(1, 13))
            require(bits == event[mask], f"individual {mask} disagree")
    for row, dev in zip(read_rows(folder / "sst-devices.csv"), out["switching"]["devices"], strict=True):
        for key in ("rms_a", "peak_a", "blocking_v", "turn_ons", "turn_offs", "diode_j", "off_va", "on_va"):
            close(float(row[key]), dev[key], key)
        close(float(row["channel_j"]), dev["conduction_j"], "channel energy")
        require(row["estimated_switching_w"] == "", "unprovided switching data")
    band = [r for r in read_rows(folder / "sst-field.csv") if r["component"] == "band_total"]
    for row, turn in zip(band, field["turn_loss_w"], strict=True):
        close(float(row["turn_loss_w"]), turn, "turn loss", rel=1e-7)
        close(float(row["time_ms"]), field["time_ms"], "cycle time")
    print("Native exports verified | waveforms, event masks, devices, FEM turns")


def verify(engine, folder=None):
    for name in ("switched", "bench"):
        project = json.loads((CASES / f"50kw-{name}.wlproj").read_bytes())
        case = json.loads((CASES / f"{name}.json").read_bytes())
        require(project["sst"] == case and project["sst_mode"], "project mismatch")
        out = result(engine, case)
        k = audit_energy(case, out)
        events = result(engine, dict(schema="wl.sst-events.v1", input=case, first=k, count=2))["events"]
        audit_events(case, out, events)
        s, rows = out["summary"], out["samples"]
        dip = min(rows, key=lambda r: r["output_v"])
        period = round(1000 * case["dab_khz"] / case["grid_hz"])
        def harmonic(order):
            values = [r['link_v'] for r in rows[-period:]]
            return abs(sum(v*complex(math.cos(t), math.sin(t)) for v, t in
                           ((v, order*i*math.tau/period) for i, v in enumerate(values)))) * 2 / period

        strongest = max(range(1, 11), key=harmonic)
        require(strongest == 2, "expected 2f ripple")
        require(abs(s["load_kw"]-50) < 0.05 and s["power_factor"] > 0.99, "regulation or PF")
        print(f'{name} | {s["grid_rms_a"]:.3f} A RMS, PF {s["power_factor"]:.5f}, '
              f'{s["load_kw"]:.3f} kW, {s["output_mean_v"]:.2f} V mean, '
              f'{s["link_max_v"]-s["link_min_v"]:.2f} V p-p, {strongest*case["grid_hz"]:.0f} Hz, '
              f'T1 peak {rows[k]["dab_peak_a"]:.3f} A at {rows[k]["time_ms"]:.2f} ms, '
              f'LV minimum {dip["output_v"]:.2f} V at {dip["time_ms"]:.2f} ms')
        if name == "bench":
            require(abs(s["grid_rms_a"]-50.) < 2, "expected about 50 A in TI test conditions")
            # Gate recurrence, measured on the simulated signals, at positive grid peak.
            window = result(engine, dict(schema="wl.sst-events.v1", input=case,
                                         first=14501, count=40))["events"]
            audit_events(case, out, window)
            for q, expected in [(1, 100.), (5, 10.), (9, 10.)]:
                mask = 1 << (q-1)
                rises = [b["record_us"] for a, b in zip(window, window[1:])
                         if (b["gates"] & mask) and not (a["gates"] & mask)]
                require(len(rises) >= 3, f"no Q{q} pulses")
                period_us = (rises[-1]-rises[0]) / (len(rises)-1)
                close(period_us, expected, f"Q{q} period (us)", rel=0.01)
            continue
        _, field = probe_field(engine, project, k)
        print(f'T1 FEM | {field["loss_w"]:.2f} W in straight section at cycle {k}, '
              f'{100*field["included_i2_fraction"]:.2f}% of I²')
        if folder:
            audit_exports(folder, out, events, field)
        double = dict(case, link_uf=320.)
        other = result(engine, double)
        peak = audit_energy(double, other)
        high = other["samples"][peak]["dab_peak_a"]
        require(high < rows[k]["dab_peak_a"] and high > project["design"]["limit"],
                "unexpected switched 320 uF screening outcome")
        print(f'320 uF | peak {high:.3f} A')


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--desktop", type=Path, help="folder produced by --sst-switches")
    args = parser.parse_args()
    try:
        verify(args.engine.resolve(), args.desktop)
    except (OSError, ValueError, ArithmeticError, KeyError, TypeError, csv.Error,
            subprocess.SubprocessError) as exc:
        parser.exit(1, f"Switched SST check failed: {exc}\n")
