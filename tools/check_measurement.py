#!/usr/bin/env python3
"""Verify the desktop's default full-bridge scope demo, optionally packaging it."""
import argparse
import bisect
import csv
import io
import json
import math
import zipfile
from pathlib import Path

PROJECT = "全桥示波器.wlproj"
RAW = "inverter-raw.csv"
SCOPE = "scope-measurement.csv"
BUNDLE = "WattLattice-scope-demo.zip"
CHANNELS = ["L1 电流", "L1 电压", "R1 电压"]
SETTINGS = dict(current_ma=50, voltage_mv=100, sample_mhz=20, ringing_pct=2,
                ringing_mhz=2, decay_ns=300, seed=42)
PREFIX = "schema,source,mode,status,time_us,"
RAW_HEADER = PREFIX + "current_a,voltage1_v,voltage2_v"
SCOPE_HEADER = (PREFIX + "clean_current_a,clean_voltage1_v,clean_voltage2_v,"
                "measured_current_a,measured_voltage1_v,measured_voltage2_v,"
                + ",".join(SETTINGS) + ",current_channel,voltage1_channel,voltage2_channel")


def check(ok, message):
    if not ok:
        raise ValueError(message)


def read_rows(data, name, header, schema, source):
    rows = csv.reader(io.StringIO(data.decode("utf-8-sig")), strict=True)
    fields = header.split(",")
    check(next(rows, None) == fields, f"{name} 表头不符")
    for number, row in enumerate(rows, 2):
        label = f"{name} 第 {number} 行"
        check(len(row) == len(fields) and row[:4] == [schema, source, "MNA", "TRANSIENT"],
              f"{label} 字段数或数据来源不符")
        if name == SCOPE:
            check(row[-3:] == CHANNELS and list(map(float, row[11:18])) == list(SETTINGS.values()),
                  f"{label} 探头或采样设置不符")
        values = list(map(float, row[4:11]))
        check(all(map(math.isfinite, values)), f"{label} 出现非有限值")
        yield values


def raw_trace(data):
    """Snap only solver roundoff to the expected 250 ns grid, keeping both edge limits."""
    rows = list(read_rows(data, RAW, RAW_HEADER, "wl.circuit-waveforms.v1", "simulation"))
    # Six periods, with extra rows for transitions at the start and end of dead time.
    ticks = [k / 4 for k in range(1201)]
    times = sorted(ticks + [t for t in ticks[1:] if t % 25 in (0, 0.5)])
    check(len(rows) == len(times), f"{RAW} 应有 {len(times)} 行数据")
    edges = []
    for k, (t, i, v, r) in enumerate(rows):
        check(abs(t - times[k]) < 1e-9 and abs(r - 8 * i) < 1e-8,
              f"{RAW} 第 {k + 2} 行时间或 R1 电压错误")
        if k and times[k - 1] == times[k]:
            check(abs(i - rows[k - 1][1]) < 1e-8, f"{t:g} µs 电感电流跳变")
            dv = v - rows[k - 1][2]
            if abs(dv) > 1e-8:
                edges.append((times[k], dv))
    check([t for t, _ in edges] == [0.5] + list(range(25, 301, 25)), "L1 电压跳变时间不符")
    return rows, times, edges


def normals(seed):
    """Reproduce the seed contract independently of the Rust RNG state and spare slot."""
    mask = (1 << 64) - 1

    def uniform(index):
        z = (seed + index * 0x9E3779B97F4A7C15) & mask
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & mask
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & mask
        return (((z ^ (z >> 31)) >> 12) + 0.5) / (1 << 52)

    k = 1
    while True:
        radius = math.sqrt(-2 * math.log(uniform(k)))
        angle = math.tau * uniform(k + 1)
        yield radius * math.cos(angle)
        yield radius * math.sin(angle)
        k += 2


def verify(files):
    project = json.loads(files[PROJECT])
    graph = project["circuit"]
    pwm = graph["pwm"]
    check(project["schema"] == "wl.desktop.v1" and project["circuit_mode"]
          and project["measurement"] == SETTINGS, "需要启用默认噪声设置的电路工程")
    check(graph["duration_us"] == 300 and pwm["enabled"]
          and [pwm[k] for k in ("frequency_khz", "duty_pct", "dead_ns", "steps_per_period",
                                "current", "voltage1", "voltage2")] == [20, 50, 500, 200, 2001, 2001, 3001],
          "工程时长、PWM 或探头设置不符")
    parts = {p["id"]: (p["kind"], p["value"]) for p in graph["parts"]}
    check(parts[1] == ("Source", 400) and parts[2001] == ("Inductor", 120)
          and parts[3001] == ("Resistor", 8000)
          and all(parts[k][0] == "Igbt" for k in range(9001, 9005)), "需要默认全桥逆变器示例")

    rows, times, edges = raw_trace(files[RAW])
    samples = list(read_rows(files[SCOPE], SCOPE, SCOPE_HEADER, "wl.scope-measurement.v1", "synthetic"))
    s = project["measurement"]
    check(len(samples) == 1 + times[-1] * s["sample_mhz"], "示波器记录长度错误")
    sigma = [s["current_ma"], s["voltage_mv"], s["voltage_mv"]]
    draws = normals(s["seed"])
    residual = [[], [], []]
    projection = energy = 0.0
    for k, sample in enumerate(samples):
        t = k / s["sample_mhz"]
        check(abs(t - sample[0]) < 1e-9, f"{SCOPE} 第 {k + 2} 行采样时间错误")
        # Binary search chooses the right limit, with no smearing across switching edges.
        left = bisect.bisect_right(times, t) - 1
        right = min(left + 1, len(times) - 1)
        f = (t - times[left]) / (times[right] - times[left]) if right > left else 0
        # Direct convolution over all jumps, independent of the solver's phasor recurrence.
        ring = s["ringing_pct"] / 100 * math.fsum(
            dv * math.exp(-1000 * (t - edge) / s["decay_ns"])
            * math.sin(math.tau * s["ringing_mhz"] * (t - edge))
            for edge, dv in edges if edge <= t)
        projection += ring * (sample[5] - sample[2])
        energy += ring * ring
        for j, name in enumerate(CHANNELS):
            x = (1 - f) * rows[left][1 + j] + f * rows[right][1 + j]
            check(abs(sample[1 + j] - x) < 1e-8, f"{t:g} µs {name} 原始插值错误")
            noise = 1000 * (sample[4 + j] - x - (ring if j == 1 else 0))
            check(abs(noise - sigma[j] * next(draws)) < 1e-5, f"{t:g} µs {name} 振铃或种子噪声错误")
            residual[j].append(noise)

    gain = projection / energy
    check(abs(gain - 1) < 0.03, "L1 振铃幅度异常")
    n = len(samples)
    report = [f"原始波形 {len(rows)} 行，采样 {n} 点，{s['sample_mhz']:g} MS/s。",
              f"L1 电压跳变 {len(edges)} 次，振铃拟合系数 {gain:.5f}，期望为 1。"]
    for name, values, target, unit in zip(CHANNELS, residual, sigma, ["mA", "mV", "mV"]):
        mean = math.fsum(values) / n
        rms = math.sqrt(math.fsum(x * x for x in values) / n)
        check(abs(mean) < 5 * target / math.sqrt(n) and abs(rms / target - 1) < 0.05,
              f"{name} 残差均值或有效值异常")
        report.append(f"{name} 残差均值 {mean:.3f} {unit}，RMS {rms:.3f} {unit}，目标 {target:g} {unit}。")
    return report


def bundle(path, files, report):
    notes = """# WattLattice 全桥逆变器示波器示例

使用 WattLattice 打开「全桥示波器.wlproj」，求解后可切换原始、含噪和噪声分量视图。
默认电路为 400 V 全桥，20 kHz、50% 占空比、500 ns 死区，负载为 120 µH 与 8 Ω 串联。

- inverter-raw.csv 来自电路瞬态仿真，标记为 simulation。开关沿同一时刻的两行分别是左、右极限。
- scope-measurement.csv 标记为 synthetic。clean 三列以 50 ns 间隔对仿真结果分段线性插值，开关沿取右极限。measured 三列叠加合成干扰。各组三列依次是 L1 电流、L1 电压、R1 电压。时间单位为 µs，电流为 A，电压为 V。
- 每次电压跳变按 2% 的幅值激励 2 MHz 衰减正弦，时间常数为 300 ns。300 µs 末端跳变后的响应超出本记录。三路高斯噪声共用种子 42，每个采样时刻按探头顺序依次取数。

数据未经过硬件实测校准。提高采样率不会提高原始求解精度。用于去噪实验时可将 measured 作为输入，clean 作为目标。划分训练集与测试集时请按独立工况分组，避免相邻采样点跨集合。

## 复核结果

解压后在本目录运行 python3 -B check_measurement.py . 即可复核。脚本逐点核验时间、插值、振铃和种子噪声，再统计扣除原始信号及振铃后的残差。校验范围限于此默认示例。

"""
    notes += "\n".join("- " + line for line in report) + "\n"
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, data in files.items():
            archive.writestr(name, data)
        archive.writestr("README.md", notes)
        archive.writestr("check_measurement.py", Path(__file__).read_bytes())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--bundle", action="store_true", help=f"write {BUNDLE} after validation")
    args = parser.parse_args()
    try:
        files = {name: (args.directory / name).read_bytes() for name in (PROJECT, RAW, SCOPE)}
        report = verify(files)
        print("校验通过", *report, sep="\n")
        if args.bundle:
            path = args.directory / BUNDLE
            bundle(path, files, report)
            print(path)
    except (OSError, ValueError, KeyError, TypeError, csv.Error) as exc:
        parser.exit(1, f"校验或打包失败，{exc}\n")


if __name__ == "__main__":
    main()
