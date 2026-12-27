"""Compare three DAB winding cases at the same 108 voltage, frequency and load points."""
import argparse
import csv
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import zipfile

sys.dont_write_bytecode = True
from check_circuit import ENGINE, close, require
from check_dab_sweep import (AXES, CHARGE_FIELDS, COLUMNS, FIXED, SCHEMA, SOLVED, ZVS_FIELDS,
                             check_csv, check_single_points, joint_verdict, screening_counts)


CASES = ("P-S-1.5mm", "P-S-P-1.5mm", "P-S-P-1.5mm-matched")
GRID = dict(vin_v=[720, 800, 880], vout_v=[288, 320, 352], frequency_khz=[45, 50, 55],
            demand=[25, 50, 75, 100])
LIMIT = 260


def encode(obj):
    return (json.dumps(obj, indent=2, ensure_ascii=False, allow_nan=False) + "\n").encode()


def table(columns, rows):
    buf = io.StringIO(newline="")
    writer = csv.DictWriter(buf, fieldnames=columns, lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    return buf.getvalue().encode()


def export_row(out, row):
    values = {key: out[key] for key in FIXED}
    values.update(row)
    values.update(out.get("charge") or {})
    for field, value in (values.pop("zvs") or {}).items():
        values["zvs_" + field] = str(value).lower() if isinstance(value, bool) else value
    demand = values.pop("demand")
    manual = out["manual_phase"]
    values.update(schema=SCHEMA, source="simulation", mode="PHASE" if manual else "POWER",
                  target_kw=None if manual else demand, requested_phase_deg=demand if manual else None,
                  margin_a=out["peak_limit_a"]-row["peak_a"] if row["peak_a"] is not None else None)
    return values


def run_case(name, folder, files, originals, engine, charge):
    def read(suffix):
        filename = name + suffix
        data = (folder / filename).read_bytes()
        originals[filename] = hashlib.sha256(data).hexdigest()
        return json.loads(data)

    project, circuit = read(".wlproj"), read("-circuit.json")
    d, window = project["design"], circuit["window"]
    op = window["dab"]
    require(project["schema"] == "wl.desktop.v1" and project["circuit"] == circuit["graph"]
            and not project["circuit"]["manual_phase"], f"{name} wrong project or control mode")
    require((d["vin"], d["vout"], d["khz"], d["kw"], d["limit"], d["gap"]) ==
            (800, 320, 50, 100, LIMIT, 1.5), f"{name} unexpected nominal conditions")
    require((op["vin_v"], op["vout_v"], op["frequency_hz"], op["target_w"], op["peak_limit_a"])
            == (800, 320, 50000, 100000, LIMIT), f"{name} nominal circuit mismatch")
    layers = [layer["turns"] for layer in window["layers"]]
    require(layers == ([20, -10] if name == CASES[0] else [10, -10, 10]),
            f"{name} unexpected layer turns")
    winding = d["winding"]
    require(winding["count"] == len(layers) and (d["np"], d["ns"]) == (20, 10)
            and winding["order"][:len(layers)] == ["Primary" if x > 0 else "Secondary" for x in layers],
            f"{name} project winding mismatch")

    axes = [", ".join(map(str, GRID[k])) for k in AXES]
    project.update(operating_view=True, sweep_settings={"power": axes},
                   circuit_mode=True, overview=False, ac_mode=False)
    request = dict(schema="wl.dab-sweep.v1", circuit=circuit, **GRID)
    if charge is not None:
        request["charge"] = charge
        project["sweep_settings"]["charge"] = [str(charge[k]) for k in CHARGE_FIELDS]
    raw = encode(request)
    result = subprocess.check_output([engine], input=raw, timeout=60)
    out = json.loads(result)
    require("error" not in out, f"{name} {out.get('error')}")
    require(all("zvs" in row for row in out["rows"]), "rebuild wl-engine with ZVS screening")
    data = table(COLUMNS, (export_row(out, row) for row in out["rows"]))
    check_csv(request, out, data)
    witnesses = check_single_points(engine, request, out)
    close(out["ratio"], 2, name + " ratio")
    close(out["resistance_mohm"], 0, name + " ideal series resistor")
    (ext,) = [p["value"] for p in circuit["graph"]["parts"] if p["kind"] == "Inductor"]
    close(out["series_uh"], out["leakage_uh"] + ext, name + " series L")
    require((ext > 0) == (name == CASES[2]), f"{name} unexpected external inductor")
    files[name + ".wlproj"] = encode(project)
    files[name + "/dab-sweep.json"] = raw
    files[name + "/dab-sweep.csv"] = data
    files[name + "/dab-sweep-results.json"] = result
    return out, witnesses


def coordinates(row):
    return tuple(row[k] for k in AXES)


def describe(row):
    v1, v2, f, p = coordinates(row)
    return f"{v1:g} / {v2:g} V、{f:g} kHz、{p:g} kW"


def compare(outputs, files):
    base, bare, matched = outputs
    close(bare["leakage_uh"], matched["leakage_uh"], "unchanged interleaved winding")
    close(base["series_uh"], matched["series_uh"], "matched total inductance")
    require(bare["series_uh"] < matched["series_uh"], "unexpected leakage order")
    comparison = []
    for a, b, c in zip(*(out["rows"] for out in outputs)):
        require(coordinates(a) == coordinates(b) == coordinates(c), "misaligned operating points")
        require(a["status"] == c["status"], "matching series inductance changed peak verdict")
        require(all(r["status"] != "NO_PHASE_BRACKET" for r in (a, b, c)),
                f"unexpected loss of phase bracket at {describe(a)}")
        for field in SOLVED + ("p90_w",):
            close(c[field], a[field], f"{describe(a)} matched {field}")
        for field in ZVS_FIELDS:
            value, reference = c["zvs"][field], a["zvs"][field]
            if isinstance(reference, bool):
                require(value is reference, f"{describe(a)} matched {field}")
            else:
                close(value, reference, f"{describe(a)} matched {field}")
        # At R=0, P(90°) scales inversely with total inductance. Increasing
        # L must increase the phase requested for each fixed positive load.
        close(b["p90_w"] * bare["series_uh"], c["p90_w"] * matched["series_uh"], "P90 × L")
        require(b["phase_deg"] < c["phase_deg"], "unexpected phase order")
        row = dict(source="simulation", vin_v=a["vin_v"], vout_v=a["vout_v"],
                   frequency_khz=a["frequency_khz"], target_kw=a["demand"])
        for label, point in zip(("ps", "psp", "matched"), (a, b, c)):
            for field in ("status", "phase_deg", "peak_a", "rms_a"):
                row[label + "_" + field] = point[field]
            row[label + "_joint"] = joint_verdict(point)
            for field in ZVS_FIELDS:
                value = point["zvs"][field]
                row[label + "_zvs_" + field] = str(value).lower() if isinstance(value, bool) else value
        row.update(delta_peak_a=c["peak_a"]-b["peak_a"], delta_rms_a=c["rms_a"]-b["rms_a"])
        comparison.append(row)
    require(len(comparison) == 108, "expected all 108 common points")
    files["comparison.csv"] = table(comparison[0].keys(), comparison)
    return comparison


def summarize(outputs, comparison, files):
    summaries = []
    for name, out in zip(CASES, outputs):
        rows = out["rows"]
        peak = max(rows, key=lambda r: r["peak_a"])
        rms = max(rows, key=lambda r: r["rms_a"])
        nominal, = [r for r in rows if coordinates(r) == (800, 320, 50, 100)]
        stats = dict(source="simulation", case=name, leakage_uh=out["leakage_uh"],
                     external_uh=out["series_uh"]-out["leakage_uh"], series_uh=out["series_uh"],
                     passed=sum(r["status"] == "PASS" for r in rows),
                     over_limit=sum(r["status"] == "PEAK_LIMIT" for r in rows),
                     no_bracket=sum(r["status"] == "NO_PHASE_BRACKET" for r in rows),
                     nominal_peak_a=nominal["peak_a"], worst_peak_a=peak["peak_a"],
                     minimum_margin_a=LIMIT-peak["peak_a"], worst_peak_at=describe(peak),
                     worst_rms_a=rms["rms_a"], worst_rms_at=describe(rms))
        for kw in GRID["demand"]:
            stats[f"pass_at_{kw}kw"] = sum(r["status"] == "PASS" and r["demand"] == kw for r in rows)
        stats.update(screening_counts(rows))
        for kw in GRID["demand"]:
            stats[f"joint_pass_at_{kw}kw"] = sum(joint_verdict(r) == "PASS" for r in rows if r["demand"] == kw)
        summaries.append(stats)
        print(f"{name} {stats['passed']}/108 peak pass, {stats['joint_pass']}/108 joint pass, "
              f"peak {peak['peak_a']:.3f} A at {describe(peak)}, "
              f"RMS {rms['rms_a']:.3f} A at {describe(rms)}")
    files["summary.csv"] = table(summaries[0].keys(), summaries)
    lines = ["# DAB 三种方案的同工况对照", "",
             "每组 108 点，输入 720 / 800 / 880 V，输出 288 / 320 / 352 V，频率 45 / 50 / 55 kHz，目标 25 / 50 / 75 / 100 kW。"
             "按 260 A 原边峰值筛选。每档功率共 27 点。", "",
             "| 工程 | 总串联电感 µH | 通过 / 超限 / 未夹根 | 各档通过数（功率升序） | 最差峰值 A | 最高有效值 A |",
             "|---|---:|---:|---:|---:|---:|"]
    for s in summaries:
        counts = " / ".join(str(s[f"pass_at_{kw}kw"]) for kw in GRID["demand"])
        lines.append(f"| [{s['case']}]({s['case']}.wlproj) | {s['series_uh']:.4f} | "
                     f"{s['passed']} / {s['over_limit']} / {s['no_bracket']} | {counts} | "
                     f"{s['worst_peak_a']:.2f} | {s['worst_rms_a']:.2f} |")
    charge = outputs[0].get("charge")
    mode = ("仅筛选换流电流方向。未提供器件电荷参数，未检查死区时间。"
            if charge is None else
            f"按每只开关的等效电容估算。原边 {charge['primary_pf']:g} pF，副边 {charge['secondary_pf']:g} pF，"
            f"死区 {charge['dead_ns']:g} ns。每侧最小有利电流按 2 Cq V / td 估算。")
    lines.extend(["", "## 峰值与换流条件联合筛选", "", mode,
                  "原边、副边按各侧实际电流单独判断，正号有利于换流。单侧计数包含死区重叠点。"
                  "联合通过要求峰值合格、两侧换流判据通过，并在启用电荷模型时排除死区重叠。"
                  "峰值超限直接排除。目标功率未夹根或峰值合格但死区重叠时需复核。", "",
                  "| 工程 | 原边通过 | 副边通过 | 死区重叠 | 双侧通过（排除已知重叠） | 联合通过 / 排除 / 复核 | 各档联合通过数 |",
                  "|---|---:|---:|---:|---:|---:|---:|"])
    for s in summaries:
        counts = " / ".join(str(s[f"joint_pass_at_{kw}kw"]) for kw in GRID["demand"])
        lines.append(f"| {s['case']} | {s['zvs_primary_ok']} | {s['zvs_secondary_ok']} | "
                     f"{s['zvs_overlap'] if charge else '未检查'} | {s['zvs_both_no_overlap']} | "
                     f"{s['joint_pass']} / {s['joint_reject']} / {s['joint_review']} | {counts} |")
    matched = summaries[-1]
    recovered = sum(r["psp_status"] == "PEAK_LIMIT" and r["matched_status"] == "PASS" for r in comparison)
    lower_peak = sum(r["delta_peak_a"] < 0 for r in comparison)
    lower_rms = sum(r["delta_rms_a"] < 0 for r in comparison)
    lines.extend(["", "## 交错绕组补偿前后", "",
                  f"P-S-P 原边增加 {matched['external_uh']:.6f} µH 理想电感后，108 点的移相角、峰值、有效值、输入及输出功率和限值判定均与 P-S 基准一致。"
                  f"相对未补偿 P-S-P，{recovered} 点由超限变为峰值通过，{lower_peak} 点峰值下降，{lower_rms} 点有效值下降。",
                  "", f"补偿后最高有效值位于 {matched['worst_rms_at']}。峰值最高的三点如下。", ""])
    for row in sorted(outputs[-1]["rows"], key=lambda r: -r["peak_a"])[:3]:
        lines.append(f"- {describe(row)}，峰值 {row['peak_a']:.2f} A，裕量 {LIMIT-row['peak_a']:+.2f} A。")
    lines.extend(["", "## 数据和适用范围", "",
                  "打开 .wlproj 进入工况扫描。各同名目录含扫描输入、引擎输出和 CSV。"
                  "可在仓库根目录执行 python3 -B tools/check_dab_sweep.py 加对应目录路径复核。",
                  "summary.csv 汇总各档通过数及最差点。comparison.csv 按工况并列三方案，delta 为补偿后减去未补偿值。"
                  "基准与补偿组的理想电路结果重复，划分训练集和验证集时需避免泄漏。",
                  "", "全部为稳态单移相仿真。漏感来自静磁场，串联电阻为零。"
                  "未计算外接电感损耗、交流铜损、铁损、开关损耗或温升。"
                  "换流筛选未求解死区瞬态，无法据此确认器件实现零电压开通或推断整机效率。"])
    files["README.md"] = ("\n".join(lines) + "\n").encode()


def build(source, dest, engine=ENGINE, charge=None):
    require(not dest.exists() or (dest.is_dir() and not any(dest.iterdir())),
            "choose a new or empty destination")
    files, originals, witnesses = {}, {}, {}
    outputs = []
    for name in CASES:
        output, witnesses[name] = run_case(name, source, files, originals, engine, charge)
        outputs.append(output)
    compare_rows = compare(outputs, files)
    summarize(outputs, compare_rows, files)
    files["manifest.json"] = encode(dict(
        schema="wl.dab-envelope.v1", source="simulation", cases=CASES, grid=GRID, demand_unit="kW",
        rows_per_case=len(compare_rows), peak_limit_a=LIMIT, source_sha256=originals,
        charge=charge, screening={k: screening_counts(o["rows"]) for k, o in zip(CASES, outputs)},
        single_point_replay_indices_zero_based=witnesses,
        sha256={name: hashlib.sha256(data).hexdigest() for name, data in files.items()}))
    dest.mkdir(parents=True, exist_ok=True)
    archive = dest / "WattLattice-dab-envelope.zip"
    with zipfile.ZipFile(archive, "x") as bundle:
        for name, data in files.items():
            (dest / name).parent.mkdir(exist_ok=True)
            with (dest / name).open("xb") as stream:
                stream.write(data)
            bundle.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)
    print(archive)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="dab-study folder from tools/dab_study.py")
    parser.add_argument("dest", type=Path, help="new or empty output directory")
    parser.add_argument("--engine", type=Path, default=ENGINE)
    parser.add_argument("--charge", type=float, nargs=3, metavar=("PRIMARY_PF", "SECONDARY_PF", "DEAD_NS"),
                        help="per-switch charge-equivalent capacitances and dead time (default: polarity only)")
    args = parser.parse_args()
    build(args.source, args.dest, args.engine.resolve(), dict(zip(CHARGE_FIELDS, args.charge)) if args.charge else None)
