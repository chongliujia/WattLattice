"""Compare foil layouts at 100 kW, with and without matching the series inductance."""
import argparse
import csv
import hashlib
import io
import json
from pathlib import Path
import zipfile

from check_circuit import close, replay, require
from foil_study import ENGINE, FIXTURE, check_ac_grid, encode, sample


def solve(project, template, order, gap, match_uh, files):
    p, ac = sample(project, template, order, 50)
    w = ac["window"]
    p["design"]["gap"] = gap
    p["reference"] = project["design"]
    for layer in w["layers"][1:]:
        layer["gap_before_mm"] = gap
    p["ac"] = ac["settings"] = dict(template["settings"], dab=True, max_order=7)
    # The schematic reads the external inductor from L1. The AC engine reads
    # it from the operating point. Keep the two inputs separate to avoid
    # counting the extra inductance twice.
    ext = 0.
    if match_uh is not None:
        ext = match_uh - replay(ENGINE, encode(w))["leakage_uh"]
        require(ext > 0, "expected lower leakage in the interleaved winding")
    (inductor,) = [part for part in p["circuit"]["parts"] if part["kind"] == "Inductor"]
    inductor["value"] = ext
    p.update(overview=False, circuit_mode=True, ac_mode=False)
    circuit = encode(dict(schema="wl.circuit.v1", graph=p["circuit"], window=w))
    point = replay(ENGINE, circuit)
    w["dab"]["external_uh"] = ext
    fields = replay(ENGINE, encode(ac))
    close(point["pout_w"], 100000, "requested power")
    close(point["rms_a"], fields["total_rms_a"], "circuit and AC current")
    if match_uh is not None:
        close(point["series_uh"], match_uh, "matched series inductance")
    margin = w["dab"]["peak_limit_a"] - point["peak_a"]
    require(point["status"] == fields["excitation_status"] ==
            ("PASS" if margin >= 0 else "PEAK_LIMIT"), "inconsistent peak limit")
    harmonics = fields["harmonics"]
    require([h["order"] for h in harmonics] == [1, 3, 5, 7], "unexpected harmonic orders")
    primary = sum(check_ac_grid(h, ac, fields) for h in harmonics)
    close(primary, fields["primary_w"], "integrated primary loss")
    close(sum(h["loss_w"] for h in harmonics), fields["loss_w"], "harmonic loss sum")
    name = f"{'-'.join(order)}-{gap:g}mm" + ("-matched" if ext else "")
    files[name + ".wlproj"] = encode(p)
    files[name + "-circuit.json"] = circuit
    files[name + "-ac.json"] = encode(ac)
    row = dict(source="simulation", case=name, layout="-".join(order), gap_mm=gap,
               frequency_hz=w["dab"]["frequency_hz"], target_w=w["dab"]["target_w"],
               leakage_uh=point["leakage_uh"], external_uh=ext, series_uh=point["series_uh"],
               phase_deg=point["phase_deg"], pout_w=point["pout_w"], peak_a=point["peak_a"],
               rms_a=point["rms_a"], margin_a=margin, peak_status=point["status"],
               window_loss_w=fields["loss_w"], primary_w=primary, secondary_w=fields["secondary_w"],
               included_i2_fraction=fields["included_i2_fraction"],
               max_mesh_change_pct=max(100*abs(1-h["coarse_w"]/h["loss_w"]) for h in harmonics))
    row.update({f"h{h['order']}_loss_w": h["loss_w"] for h in harmonics})
    print(f"{name:24} {ext:6.3f} µH external   {point['peak_a']:7.2f} A peak   "
          f"{fields['loss_w']:8.2f} W   {point['status']}")
    return row


def build(folder):
    if not __debug__:
        raise RuntimeError("Numerical checks require normal Python mode")
    project = json.loads((folder / "ac-foil.wlproj").read_bytes())
    template = json.loads((folder / "ac-input.json").read_bytes())
    require(template == json.loads(FIXTURE.read_bytes()) and not project["circuit"]["manual_phase"]
            and sample(project, template, "PS", 50)[1]["window"] == template["window"],
            "use the default desktop AC smoke example")
    files, rows = {}, []
    for order, gap in [("PS", 1.5), ("PS", 2.5), ("PSP", 1.5), ("PSPS", 1.5)]:
        rows.append(solve(project, template, order, gap, None, files))
    base = rows[0]
    for order in ("PSP", "PSPS"):
        matched = solve(project, template, order, 1.5, base["series_uh"], files)
        for field in ("phase_deg", "peak_a", "rms_a"):
            close(matched[field], base[field], "matched " + field)
        rows.append(matched)
    data = io.StringIO(newline="")
    writer = csv.DictWriter(data, fieldnames=base)
    writer.writeheader()
    writer.writerows(rows)
    files["dab-comparison.csv"] = data.getvalue().encode()
    files["manifest.json"] = encode(dict(
        schema="wl.dab-layout-study.v1", source="simulation", samples=len(rows),
        notes=[
            "合成工况。800 V / 320 V，50 kHz，目标 100 kW，峰值限制 260 A。P 为原边，S 为副边。每组采用相同总匝数和铜箔厚度，各层间距相同。",
            "matched 算例在原边串入理想电感，使总串联电感等于 P-S 1.5 mm 的静磁场漏感。未评估外接电感的损耗、体积或可实现性。",
            "打开 .wlproj 可复算电路，进入交流铜损页可复算变压器铜损。-circuit.json 通过 L1 指定外接电感，-ac.json 的激励参数已折算至原边，两者分别输入 wl-engine。",
            "window_loss_w 仅为 20 °C、300 mm 等效直段、1/3/5/7 次谐波的两侧铜损。损耗未回馈理想 DAB。未计端部、铁损、开关损耗和温升。",
            "peak_status 仅判断原边峰值。max_mesh_change_pct 为单次谐波的最大粗细网格相对变化，不代表实测误差。"
        ], sha256={n: hashlib.sha256(b).hexdigest() for n, b in files.items()}))
    dest = folder / "dab-study"
    dest.mkdir(exist_ok=True)
    with zipfile.ZipFile(dest / "dab-comparison.zip", "w") as archive:
        for name, content in files.items():
            (dest / name).write_bytes(content)
            archive.writestr(zipfile.ZipInfo(name), content, compress_type=zipfile.ZIP_DEFLATED)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="desktop smoke output directory")
    build(parser.parse_args().folder)
