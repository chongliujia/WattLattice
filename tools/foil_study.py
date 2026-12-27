"""Build a matched-current foil comparison from the desktop AC smoke examples."""
import argparse
from copy import deepcopy
import csv
import hashlib
import io
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import zipfile

sys.dont_write_bytecode = True
from check_desktop import ROOT, check_ac_grid

ENGINE = ROOT / "target/release" / ("wl-engine.exe" if os.name == "nt" else "wl-engine")
FIXTURE = ROOT / "fixtures/ac/foil.json"


def encode(obj):
    return (json.dumps(obj, indent=2, ensure_ascii=False, allow_nan=False) + "\n").encode()


def sample(project, template, order, khz):
    """Match the desktop's series turn split, retaining one common layer gap."""
    p, case = deepcopy(project), deepcopy(template)
    d, w = p["design"], case["window"]
    d["khz"] = khz
    winding = d["winding"]
    winding["count"] = len(order)
    winding["order"][:len(order)] = ["Primary" if side == "P" else "Secondary" for side in order]
    p["gaps"] = "0.5, 1, 1.5, 2"
    p["ac"] = case["settings"] = dict(case["settings"], dab=False, sine_rms_a=100., max_order=1)
    w["dab"]["frequency_hz"] = khz * 1000
    w["layers"] = []
    for i, side in enumerate(order):
        count = order.count(side)
        turns, thickness = (d["np"], d["tp"]) if side == "P" else (-d["ns"], d["ts"])
        assert turns % count == 0
        w["layers"].append(dict(turns=turns // count, thickness_mm=thickness / count,
                                gap_before_mm=d["gap"] if i else d["edge"],
                                height_mm=d["coil"], bottom_mm=(d["height"] - d["coil"]) / 2))
    return p, case


def solve(name, case, order):
    result = json.loads(subprocess.check_output([ENGINE], input=encode(case)))
    if "error" in result:
        raise ValueError(f"{name} failed with {result['error']}")
    w, s = case["window"], case["settings"]
    h, = result["harmonics"]
    assert result["source"] == "simulation" and result["excitation_status"] == "SINE"
    assert h["order"] == 1 and h["frequency_hz"] == w["dab"]["frequency_hz"]
    assert h["rms_a"] == result["total_rms_a"] == s["sine_rms_a"]
    primary = check_ac_grid(h, case, result)
    assert math.isclose(primary, result["primary_w"])
    assert math.isclose(primary + result["secondary_w"], h["loss_w"])
    assert math.isclose(result["loss_w"], h["loss_w"]) and math.isclose(result["dc_w"], h["dc_w"])
    assert max(h["current_error"], h["balance_error"]) < 1e-7
    layers = w["layers"]
    return dict(schema="wl.foil-comparison.v1", source="simulation", case_file=name,
                layer_order="-".join(order), layer_turns="|".join(str(l["turns"]) for l in layers),
                width_mm=w["width_mm"], height_mm=w["height_mm"], path_mm=result["path_mm"],
                coil_mm=layers[0]["height_mm"], edge_mm=layers[0]["gap_before_mm"],
                gap_mm=layers[1]["gap_before_mm"], fill=s["fill"], temperature_c=s["temperature_c"],
                frequency_hz=h["frequency_hz"], primary_rms_a=h["rms_a"],
                secondary_rms_a=h["rms_a"] * result["ratio"], skin_mm=h["skin_mm"],
                resolution=s["resolution"], cells=len(h["cells"]), rdc_mohm=h["rdc_mohm"],
                rac_mohm=h["rac_mohm"], rac_over_rdc=h["rac_mohm"] / h["rdc_mohm"],
                leakage_uh=h["leakage_uh"], dc_w=h["dc_w"], loss_w=h["loss_w"],
                primary_w=result["primary_w"], secondary_w=result["secondary_w"],
                coarse_w=h["coarse_w"], mesh_change_pct=100 * abs(h["loss_w"]-h["coarse_w"]) / h["loss_w"],
                balance_error=h["balance_error"], current_error=h["current_error"])


def build(folder):
    if not __debug__:
        raise RuntimeError("Use normal Python mode so numerical checks are enabled")
    project = json.loads((folder / "ac-foil.wlproj").read_bytes())
    template = json.loads((folder / "ac-input.json").read_bytes())
    assert template == json.loads(FIXTURE.read_bytes()), "Use the default desktop AC smoke example"
    assert project["schema"] == "wl.desktop.v1" and project["ac_mode"] and project["ac"] == template["settings"]
    d, w = project["design"], template["window"]
    assert d["winding"]["primary"] == d["winding"]["secondary"] == "Foil"
    assert (d["width"], d["height"], d["length"]) == (w["width_mm"], w["height_mm"], w["path_mm"][0])
    assert sample(project, template, "PS", 50)[1]["window"] == w

    files, rows = {}, []
    for order in ("PS", "PSP", "PSPS"):
        for khz in (1, 10, 25, 50, 100):
            p, case = sample(project, template, order, khz)
            stem = f"{'-'.join(order)}-{khz:03}kHz"
            name = stem + ".json"
            rows.append(solve(name, case, order))
            files[name] = encode(case)
            if khz == 50:
                files[stem + ".wlproj"] = encode(p)
                print(stem, f"{rows[-1]['loss_w']:.4f} W, mesh change {rows[-1]['mesh_change_pct']:.3f}%")

    buf = io.StringIO(newline="")
    writer = csv.DictWriter(buf, fieldnames=rows[0].keys())
    writer.writeheader()
    writer.writerows(rows)
    files["foil-comparison.csv"] = buf.getvalue().encode()
    files["manifest.json"] = encode({
        "schema": "wl.foil-study.v1", "source": "simulation", "samples": len(rows),
        "notes": [
            "合成铜箔算例，原边正弦电流固定为 100 A RMS。各侧总匝数与铜用量相同，每增加一个层间界面就多占用 1.5 mm。",
            "仅计算二维矩形窗口的 300 mm 等效直段。未计入端部、温升反馈、磁芯损耗或实际 DAB 工作点。",
            "阻抗折算到原边。dc_w 为相同有效值下的直流电阻损耗，loss_w 为两侧交流铜损之和。",
            "mesh_change_pct 为粗细网格损耗差的绝对值除以细网格损耗再乘 100，不能用作实测误差。",
            "将 case_file 指向的 JSON 通过标准输入送入 wl-engine 即可复算。在桌面版打开 .wlproj 可查看 50 kHz 对照。",
        ],
        "files": {n: {"sha256": hashlib.sha256(b).hexdigest()} for n, b in files.items()},
    })
    target = folder / "foil-study"
    target.mkdir(exist_ok=True)
    archive = target / "foil-comparison.zip"
    with zipfile.ZipFile(archive, "w") as bundle:
        for name, content in files.items():
            (target / name).write_bytes(content)
            bundle.writestr(zipfile.ZipInfo(name), content, compress_type=zipfile.ZIP_DEFLATED)
    print(f"{len(rows)} verified samples in {archive}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="desktop smoke output directory")
    build(parser.parse_args().folder)
