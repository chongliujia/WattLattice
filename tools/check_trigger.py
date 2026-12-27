#!/usr/bin/env python3
"""Independently check and optionally package the desktop PWM jitter example."""
import argparse
import bisect
import csv
import io
import json
import math
import zipfile
from pathlib import Path

PROJECT = "Full Bridge.wlproj"
RAW = "jitter-raw.csv"
RISE = "trigger-rise.csv"
FALL = "trigger-fall.csv"
CHANNELS = ["L1 电流", "L1 电压", "R1 电压"]
RAW_HEADER = "schema,source,mode,status,time_us,current_a,voltage1_v,voltage2_v"
STREAM_HEADER = ("schema,source,time_us,current_a,voltage1_v,voltage2_v,"
                 "current_channel,voltage1_channel,voltage2_channel,seed")
# All times below are in µs. The CSV keeps the native integration grid.
PERIOD, DEAD, JITTER = 50., .5, 1.
SPAN, PRE, STEP = 300., .20, .25
EPS = 1e-8


def check(ok, message):
    if not ok:
        raise ValueError(message)


def project(data):
    doc = json.loads(data)
    graph = doc["circuit"]
    pwm = graph["pwm"]
    check(doc["schema"] == "wl.desktop.v1" and doc["circuit_mode"]
          and doc.get("measurement") is None, "需要关闭合成测量的全桥电路工程")
    check(graph["duration_us"] == SPAN and pwm["enabled"]
          and [pwm[k] for k in ("frequency_khz", "duty_pct", "dead_ns", "steps_per_period",
                                "current", "voltage1", "voltage2")] == [20, 50, 500, 200, 2001, 2001, 3001]
          and all(pwm.get(k, 0) == 0 for k in ("coss_pf", "bus_nh", "bus_mohm"))
          and pwm["jitter_ns"] == 1000 and pwm.get("jitter_seed", 42) == 42,
          "需要全桥 20 kHz、1000 ns 周期抖动、种子 42 和默认探头")
    parts = {p["id"]: p for p in graph["parts"]}
    for k, kind, v in [(1, "Source", 400), (2001, "Inductor", 120), (3001, "Resistor", 8000)]:
        check((parts[k]["kind"], parts[k]["value"]) == (kind, v), "需要 400 V、120 µH、8 Ω 全桥")
    for k, gate in enumerate(("High", "Low", "Low", "High"), 9001):
        p = parts[k]
        check((p["kind"], p["gate"], p["phase_deg"], p["value"]) == ("Igbt", gate, 0, 20),
              "开关参数与默认全桥不同")


def read(data, name):
    rows = csv.reader(io.StringIO(data.decode("utf-8-sig")), strict=True)
    header = (RAW_HEADER if name == RAW else STREAM_HEADER).split(",")
    check(next(rows, None) == header, f"{name} 表头错误")
    result = []
    for n, row in enumerate(rows, 2):
        msg = f"{name} 第 {n} 行"
        check(len(row) == len(header), f"{msg} 列数错误")
        if name == RAW:
            check(row[:4] == ["wl.circuit-waveforms.v1", "simulation", "MNA", "TRANSIENT"],
                  f"{msg} 原始仿真来源错误")
            values = row[4:]
        else:
            check(row[:2] == ["wl.scope-stream.v1", "simulation"]
                  and row[6:9] == CHANNELS and not row[9], f"{msg} 采集来源或探头错误")
            values = row[2:6]
        sample = tuple(map(float, values))
        check(all(map(math.isfinite, sample)) and sample[0] >= 0, f"{msg} 数值无效")
        result.append(sample)
    check(len(result) >= 2, f"{name} 缺少波形")
    return result


def boundary(k):
    """Rebuild the absolute period boundaries for seed 42 by cycle index."""
    if k == 0:
        return 0.
    mask = (1 << 64) - 1
    z = ((42 ^ 0xD1B54A32D192ED03) + k * 0x9E3779B97F4A7C15) & mask
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & mask
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & mask
    return k * PERIOD + JITTER * ((((z ^ (z >> 31)) >> 11) / 2**53) - .5)


def check_trace(trace, name):
    # A PWM edge must have both limits, even when commutation through
    # antiparallel diodes leaves the inductor voltage unchanged.
    start, end = trace[0][0], trace[-1][0]
    check(SPAN - 2 * STEP - EPS <= end - start <= SPAN + EPS, f"{name} 窗口长度错误")
    edges = []
    for k in range(max(0, int(start / PERIOD) - 1), int(end / PERIOD) + 2):
        a, b = boundary(k), boundary(k + 1)
        mid = (a + b) / 2
        edges.extend([(a, 0), (a + DEAD, 1), (mid, 0), (mid + DEAD, -1)])
    times = [t for t, _ in edges]
    expected = [t for t in times if t > 0 and start - EPS <= t <= end + EPS]
    actual = [b[0] for a, b in zip(trace, trace[1:]) if a[0] == b[0]]
    check(len(actual) == len(expected)
          and all(abs(a - b) < EPS for a, b in zip(actual, expected)),
          f"{name} PWM 边沿、500 ns 死区或重复时刻错误")
    for n, (t, i, vl, vr) in enumerate(trace):
        msg = f"{name} 第 {n+2} 行"
        check(abs(vr - 8 * i) < 1e-7, f"{msg} R1 电压不符")
        left = n + 1 < len(trace) and trace[n+1][0] == t
        drive = edges[bisect.bisect_right(times, t + EPS) - 1 - int(left)][1]
        # The two conducting IGBTs drop 1.2 V + 20 mΩ each. In reverse
        # conduction the two freewheel diodes drop 0.7 V + 10 mΩ each.
        if abs(i) > 1e-6 or t <= DEAD + EPS:
            if i * drive > 0 or (drive and t <= DEAD + EPS):
                bridge = drive * 397.6 - .04 * i
            elif t <= DEAD + EPS:
                bridge = 0.
            else:
                bridge = -math.copysign(401.4, i) - .02 * i
            check(abs(vl + vr - bridge) < 1e-5, f"{msg} 桥压与开关状态不符")
        if n:
            prev, i0, v0, _ = trace[n-1]
            dt = t - prev
            check(0 <= dt <= STEP + EPS, f"{msg} 时间倒退或缺少积分点")
            # Trapezoidal volt-seconds. Allow for the diode knee at i=0.
            tol = 1e-8 if not dt else (.01 if i * i0 < 0 else .0001)
            check(abs(i - i0 - (vl + v0) * dt / 240) < tol, f"{msg} 电感电流不连续或伏秒不符")
    return actual


def capture(trace, rising):
    label = "上升沿" if rising else "下降沿"
    direction = 1 if rising else -1
    start, end = trace[0][0], trace[-1][0]
    candidates = []
    for (t0, i0, _, _), (t1, i1, _, _) in zip(trace, trace[1:]):
        if i0 * direction < 0 <= i1 * direction:
            trigger = t0 - i0 * (t1 - t0) / (i1 - i0)
            # First and last rows are native samples inside the time window.
            if (-EPS <= start - (trigger - PRE * SPAN) <= STEP + EPS
                    and -EPS <= trigger + (1 - PRE) * SPAN - end <= STEP + EPS):
                candidates.append(trigger)
    check(len(candidates) == 1, f"{label}未在窗口 20% 处检测到唯一的 L1 电流 0 A 交点")
    return f"{label}触发 {candidates[0]:.6f} µs，窗口 {start:.6f} 至 {end:.6f} µs，共 {len(trace)} 行。"


def verify(files):
    project(files[PROJECT])
    raw = read(files[RAW], RAW)
    check(raw[0][:2] == (0., 0.) and abs(raw[-1][0] - SPAN) < EPS, "原始仿真起止状态错误")
    edges = check_trace(raw, RAW)
    # The first gate turn-on follows the initial dead time.
    starts = [t - DEAD for t in edges[::4]]
    periods = [b - a for a, b in zip(starts, starts[1:])]
    check(len(periods) >= 5 and max(periods) - min(periods) > .1
          and max(abs(p - PERIOD) for p in periods) <= JITTER + EPS, "周期未抖动或超出上限")
    report = [f"完整 PWM 周期 {min(periods):.6f} 至 {max(periods):.6f} µs，死区 500 ns。"]
    for name in [RISE, FALL]:
        trace = read(files[name], name)
        check_trace(trace, name)
        report.append(capture(trace, name == RISE))
    return report


def bundle(folder, files, report):
    path = folder / "WattLattice-trigger.zip"
    notes = """# WattLattice full-bridge trigger example

These are simulated data without hardware calibration. Open `Full Bridge.wlproj`, run with F5, and select **Live → Trigger**. Select L1 current at 0 A with a rising or falling edge. The 300 µs window includes 20% pretrigger. Synthetic measurement noise and optional parasitics are off.

The 400 V, 20 kHz bridge drives a 120 µH inductor and an 8 Ω resistor in series. The duty cycle is 50%, dead time is 500 ns and the period deviation is bounded by 1000 ns with seed 42. The single run (`jitter-raw.csv`) and two captures (`trigger-rise.csv` and `trigger-fall.csv`) share this operating condition. Keep the three files together when splitting a dataset. Times are absolute in µs. Channels are L1 current in A, L1 voltage in V and R1 voltage in V. Repeated times mark the two sides of an edge.

After extraction, run `python3 -B check_trigger.py .` to verify gate timing, circuit equations and trigger positions. Captures contain the original integration points within the window. Endpoint gaps can be up to 0.25 µs.

## WattLattice 全桥触发示例

全部记录均为电路仿真，关闭合成测量及可选寄生参数，未经实机校准。400 V、20 kHz 全桥驱动 120 µH 和 8 Ω 串联负载，占空比 50%，死区 500 ns，周期偏差上限 1000 ns，种子 42。

打开 `Full Bridge.wlproj`。jitter-raw.csv 是 F5 单次记录。trigger-rise.csv、trigger-fall.csv 来自「连续」的 L1 电流 0 A 上升沿和下降沿触发，窗口 300 µs，预触发 20%。触发设置不改变原始数据。各文件使用绝对时间 µs，依次记录 L1 电流 A、L1 电压 V、R1 电压 V。重复时间表示 PWM 沿的左、右极限。三个文件属于同一工况，不应跨训练集和测试集分配。

解压后运行 python3 -B check_trigger.py . 复核。脚本根据种子重建 PWM 边沿，检查死区、电路方程和触发交点。窗口仅含原始积分点，首末样本距离窗口边界至多 0.25 µs。
"""
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for name, data in files.items():
            z.writestr(name, data)
        z.write(Path(__file__), "check_trigger.py")
        z.writestr("README.md", notes + "\n" + "\n".join(report) + "\n")
    print(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--bundle", action="store_true", help="package the checked example")
    args = parser.parse_args()
    try:
        files = {k: (args.directory / k).read_bytes() for k in (PROJECT, RAW, RISE, FALL)}
        report = verify(files)
        print(*report, sep="\n")
        if args.bundle:
            bundle(args.directory, files, report)
    except (OSError, ValueError, TypeError, OverflowError, KeyError, csv.Error) as exc:
        parser.exit(1, f"校验失败，{exc}\n")


if __name__ == "__main__":
    main()
