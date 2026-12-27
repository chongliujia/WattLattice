#!/usr/bin/env python3
"""Check and optionally bundle the desktop full-bridge acquisition examples."""
import argparse
import cmath
import csv
import math
import json
import zipfile
from pathlib import Path

N = 6001
FS = 20_000_000
CHANNELS = ["L1 电流", "L1 电压", "R1 电压"]
SPECTRUM = ("schema,source,channel_index,channel,rms_unit,db_unit,input_rows,samples,"
            "sample_hz,resolution_hz,nyquist_hz,resampled,window,coherent_gain,enbw_hz,"
            "dc_removed,frequency_hz,rms,db,in_emi_band,limits")
STREAM = ("schema,source,time_us,current_a,voltage1_v,voltage2_v,current_channel,"
          "voltage1_channel,voltage2_channel,seed")


def check(condition, message):
    if not condition:
        raise ValueError(message)


def records(folder, name, header):
    with (folder / name).open(encoding="utf-8-sig", newline="") as f:
        rows = csv.reader(f, strict=True)
        fields = header.split(",")
        check(next(rows, None) == fields, f"{name} 表头错误")
        for k, row in enumerate(rows, 2):
            check(len(row) == len(fields), f"{name} 第 {k} 行列数错误")
            yield row


def reference(folder):
    header = ("schema,source,mode,status,time_us,clean_current_a,clean_voltage1_v,clean_voltage2_v,"
              "measured_current_a,measured_voltage1_v,measured_voltage2_v,current_ma,voltage_mv,"
              "sample_mhz,ringing_pct,ringing_mhz,decay_ns,seed,current_channel,voltage1_channel,"
              "voltage2_channel")
    data = []
    for k, row in enumerate(records(folder, "scope-measurement.csv", header)):
        check(row[:4] == ["wl.scope-measurement.v1", "synthetic", "MNA", "TRANSIENT"]
              and abs(float(row[4]) - k / 20) < 1e-9 and row[-3:] == CHANNELS
              and list(map(float, row[11:18])) == [50, 100, 20, 2, 2, 300, 42],
              f"合成测量第 {k + 2} 行与全桥默认参数不符")
        sample = tuple(map(float, row[8:11]))
        check(all(map(math.isfinite, sample)), "合成测量含非有限值")
        data.append(sample)
    check(len(data) == N, f"合成测量应有 {N} 点")
    return data


def spectrum(rows, samples):
    mean = math.fsum(s[1] for s in samples) / N
    # Combine the periodic Hann taper and its 0.5 coherent-gain correction.
    x = [(s[1] - mean) * (1 - math.cos(math.tau * j / N)) for j, s in enumerate(samples)]
    df = FS / N
    lines, band = {}, {}
    for k, row in enumerate(rows, 1):
        msg = f"第 {k} 条谱线"
        check(row[:6] == ["wl.scope-spectrum.v1", "synthetic", "2", CHANNELS[1], "V", "dBµV"]
              and int(row[6]) == int(row[7]) == N and float(row[8]) == FS
              and math.isclose(float(row[9]), df) and float(row[10]) == FS / 2
              and row[11:13] == ["false", "hann_periodic"] and float(row[13]) == 0.5
              and math.isclose(float(row[14]), 1.5 * df) and row[15] == "true",
              f"{msg} 数据源、通道、窗函数或采样设置不符")
        hz, rms = map(float, row[16:18])
        check(math.isclose(hz, k * df) and math.isfinite(rms) and rms >= 0, f"{msg} 频率或幅值错误")
        check((not row[18] if rms == 0 else abs(float(row[18]) - 20 * math.log10(rms) - 120) < 1e-7),
              f"{msg} dBµV 换算错误")
        inside = 150_000 <= hz <= min(30_000_000, FS / 2)
        check(row[19] == str(inside).lower() and "aliasing_possible" in row[20]
              and "no_compliance" in row[20], f"{msg} 初筛频段或限制标记错误")
        lines[k] = rms
        if inside:
            band[k] = rms
    check(len(lines) == N // 2, f"应有 {N // 2} 条正频率谱线")
    check(max(lines, key=lines.get) == 6 and max(band, key=band.get) == 54,
          "L1 主峰或 150 kHz 至 10 MHz 初筛峰位置错误")
    for k in (6, 54):
        dft = sum(v * cmath.exp(-1j * math.tau * k * j / N) for j, v in enumerate(x))
        check(abs(lines[k] - math.sqrt(2) * abs(dft) / N) < 1e-7, f"第 {k} 条谱线与直接 DFT 不符")
    # Parseval applies to the windowed signal. The exported spectrum omits its DC bin.
    ac_power = math.fsum(v * v for v in x) / N - (math.fsum(x) / N) ** 2
    check(math.isclose(math.fsum(y * y for y in lines.values()), ac_power, rel_tol=1e-10),
          "频谱总能量与加窗波形不符")
    return (f"L1 电压 {len(lines)} 条谱线，主峰 {6*df/1000:.3f} kHz、{lines[6]:.3f} V RMS，"
            f"初筛峰 {54*df/1000:.3f} kHz、{lines[54]:.3f} V RMS。")


def noise(index):
    """Random access to the seed-42 Gaussian sequence, three draws per sample."""
    mask = (1 << 64) - 1

    def uniform(i):
        z = (42 + i * 0x9E3779B97F4A7C15) & mask
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & mask
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & mask
        return (((z ^ (z >> 31)) >> 12) + 0.5) / (1 << 52)

    pair = 2 * (index // 2)
    phase = math.tau * uniform(pair + 2)
    return math.sqrt(-2 * math.log(uniform(pair + 1))) * (math.sin if index % 2 else math.cos)(phase)


def stream(rows, samples, extended):
    start = None
    total = 0
    # Check the last two 50 µs cycles have settled before using the last as a template.
    def baseline(k, j):
        return samples[k][j] - (0.05 if j == 0 else 0.1) * noise(3 * k + j)

    for row in rows:
        check(row[:2] == ["wl.scope-stream.v1", "synthetic"] and row[6:9] == CHANNELS
              and row[9] == "42", f"连续采集第 {total + 2} 行来源、探头或种子错误")
        t, *values = map(float, row[2:6])
        check(math.isfinite(t) and t >= 0 and all(map(math.isfinite, values)), "连续采集数值无效")
        if start is None:
            start = round(t * 20)
        k = start + total
        check(abs(t - k / 20) < 1e-9, f"连续采集第 {total + 2} 行偏离 50 ns 时间网格")
        for j, v in enumerate(values):
            if k < N:
                ok = abs(v - samples[k][j]) < 1e-7
            else:
                # 20 kHz PWM at 20 MS/s. Compare at equal phase, after removing
                # noise at each absolute sample index. This retains the ringing.
                ref = 5000 + k % 1000
                limit = 1e-5 if j == 0 else 1e-4
                template = baseline(ref, j)
                check(abs(template - baseline(ref - 1000, j)) < 5 * limit,
                      "全桥尚未接近周期稳态，无法用末周期核验延长段")
                actual = v - (0.05 if j == 0 else 0.1) * noise(3 * k + j)
                ok = abs(actual - template) < limit
            check(ok, f"{t:g} µs {CHANNELS[j]} 与含噪采集参考不符")
        total += 1
    check(2 <= total <= N, "连续采集应有 2 至 6001 点")
    end = start + total - 1
    check(start == 0 or total >= N - 1, "滚动采集窗口缺少样本")
    check(not extended or end >= N, "连续采集末端尚未超过 300 µs")
    report = f"连续采集 {total} 点，{start/20:g} 至 {end/20:g} µs，步长 50 ns，三路含噪信号通过。"
    if end >= N:
        report += f"超过 300 µs 的 {min(total, end + 1 - N)} 点以绝对噪声序号与末周期同相位波形复核。"
    return report


def turnoff(folder):
    project = json.loads((folder / "寄生开关沿.wlproj").read_text(encoding="utf-8"))
    graph = project["circuit"]
    pwm = graph["pwm"]
    check(not project.get("measurement") and graph["duration_us"] == 26
          and [pwm[k] for k in ("coss_pf", "bus_nh", "bus_mohm")] == [2000, 50, 80]
          and [pwm[k] for k in ("current", "voltage1", "voltage2")] == [2001, 9001, 1],
          "关断示例的探头、测量或寄生参数不同")
    header = "schema,source,mode,status,time_us,current_a,voltage1_v,voltage2_v"
    trace = []
    for row in records(folder, "turnoff.csv", header):
        values = tuple(map(float, row[4:]))
        check(row[:4] == ["wl.circuit-waveforms.v1", "simulation", "MNA", "TRANSIENT"]
              and all(map(math.isfinite, values)) and (not trace or values[0] >= trace[-1][0]),
              "关断时域数据来源、时间或数值异常")
        trace.append(values)
    check(trace and trace[0][0] == 0 and math.isclose(trace[-1][0], 26), "关断记录时间范围错误")
    # Initially the two floating bridge legs have equal equivalent capacitance Coss/2.
    alpha = 0.08 / (2 * 50e-9)
    tp = math.pi / math.sqrt(1 / (50e-9 * 2e-9) - alpha * alpha)
    start = max((v, t) for t, _, _, v in trace if t < 0.05)
    check(abs(start[0] - 400 * (1 + math.exp(-alpha * tp))) < 2
          and abs(start[1] - tp * 1e6) < .002, "上电过冲与 RLC 阶跃响应不符")
    peak, t1 = max((v, t) for t, _, v, _ in trace if 25 <= t < 25.1)
    following, t2 = max((v, t) for t, _, v, _ in trace if 25.1 <= t < 25.2)
    check(486 < peak < 488 and 479 < following < peak and .085 < t2 - t1 < .093,
          "Q1 关断峰值或振荡周期偏离基准")
    return f"Q1 关断首峰 {peak:.3f} V，次峰 {following:.3f} V，间隔 {(t2-t1)*1000:.2f} ns。"


def bundle(folder, report):
    import check_measurement
    files = {name: (folder / name).read_bytes()
             for name in (check_measurement.PROJECT, check_measurement.RAW, check_measurement.SCOPE)}
    check_measurement.verify(files)
    path = folder / "WattLattice-acquisition.zip"
    notes = """# WattLattice 全桥连续仿真与关断示例

两组数据均为仿真或合成测量，未经样机校准。请按工况划分数据，避免相邻点或同一记录的不同表示跨训练集和测试集。

1. 打开全桥示波器.wlproj，点「连续」看启动和滚动采集。inverter-raw.csv 为单次仿真，scope-measurement.csv 为配对采样。scope-stream.csv 为连续采集暂停窗口，使用绝对时间。电流、电压 1、电压 2 依次为 L1 电流、L1 电压和 R1 电压。20 MS/s，种子 42。scope-spectrum.csv 来自单次记录的含噪 L1 电压，去直流并加周期 Hann 窗，幅值为单边 RMS。150 kHz 至 10 MHz 内的筛查不能判定 EMI 合规。
2. 打开寄生开关沿.wlproj 并在宽窗口点两次「下一沿」。turnoff.csv 的三路依次为 L1 电流、Q1 电压和 V1 外部端口电压。每管固定 2000 pF，母排 50 nH 与 80 mΩ，关闭合成测量。上电冲击与 25 µs 关断分开分析。
3. 时域单位为 µs、A 和 V。原始记录在 PWM 沿用同一时间的两行表示左、右极限。解压后运行 python3 -B check_measurement.py . 和 python3 -B check_acquisition.py . --extended 复核。
"""
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, data in files.items():
            archive.writestr(name, data)
        for name in ("寄生开关沿.wlproj", "turnoff.csv", "scope-stream.csv", "scope-spectrum.csv"):
            archive.write(folder / name, name)
        for script in [Path(check_measurement.__file__), Path(__file__)]:
            archive.write(script, script.name)
        archive.writestr("README.md", notes + "\n" + "\n".join(report) + "\n")
    print(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--extended", action="store_true", help="require live samples beyond 300 µs")
    parser.add_argument("--bundle", action="store_true", help="check and package both examples")
    args = parser.parse_args()
    try:
        ref = reference(args.directory)
        report = [spectrum(records(args.directory, "scope-spectrum.csv", SPECTRUM), ref),
                  stream(records(args.directory, "scope-stream.csv", STREAM), ref,
                         args.extended or args.bundle),
                  turnoff(args.directory)]
        print(*report, sep="\n")
        if args.bundle:
            bundle(args.directory, report)
    except (OSError, ValueError, OverflowError, KeyError, csv.Error) as exc:
        parser.exit(1, f"校验失败，{exc}\n")


if __name__ == "__main__":
    main()
