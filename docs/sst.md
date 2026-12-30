# 50 kW single-cell SST simulation

The [switched desktop project](../fixtures/sst/v1/50kw-switched.wlproj) and [engine input](../fixtures/sst/v1/switched.json) model the **grid-to-load** path in Figure 2-1 of the [TI TIDA-011012 design guide](https://www.ti.com/lit/ug/tidufj2a/tidufj2a.pdf#page=3). We use the drawing labels 1.1 kV AC, 2 kV link and 1.5 kV output. Tables 1-1 and 1-2 give different nominal values of 1 kV RMS and 2.2 kV on the input side. The example uses 10 kHz unipolar modulation and a 100 kHz DAB as in the [TI design overview](https://www.ti.com/tool/TIDA-011012). The [guide's test discussion](https://www.ti.com/lit/ug/tidufj2a/tidufj2a.pdf#page=12) identifies 160 µF of link capacitance. The load step and controller settings below are WattLattice test conditions.

## Switched model and schematic

Open **New project → Quick start → Initial circuit → 50 kW SST · 12 switches**. The diagram is a parameter editor for a fixed power path. You can select components, drag their positions, pan and zoom. Wire routing follows placement. Topology changes, MCU firmware and the sensing boards in the source drawing are outside the editor.

![Editable 12-device power stage](images/sst-editor-en.png)

The event solver advances grid current, MV capacitor voltage, T1 leakage current and LV capacitor voltage together by implicit midpoint integration. It splits intervals at carrier and gate edges, dead-time expiration, diode current zeros and load changes. The initial leakage current and the rectifier power feed-forward use the analytical SPS solution. Actual DAB power comes from the switched circuit. The default step cap is one forty-eighth of a DAB period, reduced eightfold on opposed bridge ramps.

Each channel uses an illustrative 20 mΩ on-resistance. The shared driver delay is 100 ns of dead time with a 2.5 V body-diode drop. During dead time, current polarity selects the conducting diode. At zero current the freewheeling path can open. **Gate timing → Go to peak** selects the DAB interval with highest absolute primary current. Gate and diode masks use bit 0 for Q1. Two rows at the same instant show the limits before and after a transition.

![Primary and secondary voltage, leakage current, gates and diode conduction](images/sst-gates-en.png)

**SiC devices** reports RMS, peak, blocking voltage, channel and diode losses over the full run. Off intervals are included in RMS. User-supplied Eon and Eoff at 2 kV and 50 A scale linearly with the product of bus voltage and forward current at each event. A zero input omits that term. If both are missing, the CSV estimate stays blank. This estimate is excluded from the dynamic energy balance. Blocking stress excludes parasitic overshoot.

### What changes at 50 kW?

The figure-based examples assume a 50 Hz grid, 3 mH and 0.1 Ω line impedance, 160 µF MV capacitance, 200 µF LV capacitance, 24/16 turns, and 40 µH and 100 mΩ total primary-referred series impedance. The assumed loads are 90 Ω before 60 ms and 45 Ω after. The full observation window is 160 ms.

| DAB model | Link capacitor | Link ripple in last 20 ms | Lowest output | T1 peak over 160 ms |
| --- | --- | --- | --- | --- |
| Periodic | 160 µF | 508.93 V p-p | 1447.41 V | 58.14 A |
| Switched | 160 µF | 507.76 V p-p | 1457.54 V | 60.99 A |
| Periodic | 320 µF | 252.82 V p-p | 1447.47 V | 48.97 A |
| Switched | 320 µF | 260.31 V p-p | 1463.36 V | 52.66 A |

The 50 A project screen is specific to the illustrative transformer. At 320 µF the two models give different decisions. The comparison changes both the DAB dynamics and semiconductor assumptions. It does not isolate dead time as the cause.

### Selected-cycle electromagnetic field

At **T1 field** the selected current is periodically extended. Piecewise-linear integration extracts DC and each harmonic, including even orders. The 2D foil window FEM solves each nonzero harmonic separately. The field page displays the per-turn spectrum, current and loss density, current-squared coverage and mesh change. DC transport loss uses uniform conductor current. The project mesh defaults to two cells per skin depth in this example. Reducing the harmonic cutoff allows a finer mesh within the same grid budget.

![Local foil field and per-turn loss](images/sst-field-en.png)

At the switched 160 µF record peak (cycle 9252, ending at 92.52 ms), the illustrative solid foils and 300 mm straight section give about 2.03 kW through H5. At 34.8 A RMS the assumed 100 mΩ series branch gives about 121 W. The largest mesh change is about 8.3%. **The assumed geometry and series loss need reconciliation.** This is a local calculation with a one-way current input. Do not add this number to circuit losses or interpret it as average transformer loss. Validate foil dimensions, segmentation, interleaving, conductivity, measured impedance, spectral truncation and mesh convergence before using it.

### Comparison with public test conditions

The [benchmark project](../fixtures/sst/v1/50kw-bench.wlproj) and [JSON](../fixtures/sst/v1/bench.json) use 1 kV RMS, 2.25 kV link reference, 1.5 kV output and a constant 45 Ω load. The settings follow [TI sections 3.2 and 3.3.1](https://www.ti.com/lit/ug/tidufj2a/tidufj2a.pdf#page=10). Their LV controller targets current. This example controls voltage into a resistor with ideal grid phase.

| Observable | Public test | Switched example |
| --- | --- | --- |
| Grid current and power factor | About 50 A RMS, close to unity | 50.55 A RMS, 0.99895 |
| AFE and DAB switching | 10 kHz and 100 kHz | 10 kHz and 100 kHz, checked at gate edges |
| MV link ripple | 100 Hz | Dominant component 100 Hz |
| DC output | 1.5 kV, 50 kW | 1499.96 V, 49.998 kW |

The published figures and text support a check of operating conditions and waveform features. A calibrated phase-aligned trace, switching transients and measured efficiency have not been reproduced.

## Cycle-average model


Open **New project → Quick start → Initial circuit → 50 kW SST**. The new project starts solving automatically. For an existing project, Ctrl/Cmd+4 opens SST using its saved SST settings or the example defaults. The [periodic project](../fixtures/sst/v1/50kw.wlproj) uses [this JSON](../fixtures/sst/v1/case.json). The path diagram shows the modeled stages. The **Circuits** workspace continues to hold the separate, editable DAB schematic.

| Figure 2-1 | Simulation |
| --- | --- |
| AC input, Q1–Q4 | Single phase at 50 Hz with an assumed 3 mH and 0.1 Ω line branch. The current controller predicts one carrier period ahead using known grid phase. A PI controller regulates link energy with a twice-line-frequency ripple reference. The integrator splits steps at unipolar PWM edges. |
| MV link | A precharged capacitor exchanges energy with both bridges. Its voltage is a state variable. |
| Q5–Q8, T1, Q9–Q12 | Once per DAB period, the current bus voltages determine a new periodic RL solution at the commanded single phase shift (SPS). The output energy PI commands 0–90°. The model uses separate input and output powers including series loss. |
| LV output | An assumed 200 µF capacitor starts at 1.5 kV. At 60 ms the resistance changes from 90 Ω to 45 Ω. Load power varies with the square of actual output voltage. |

T1 defaults to 24/16 turns, 40 µH and 100 mΩ referred to the primary. The total inductance includes about 12.20 µH of 2D window leakage and 27.80 µH external. **Use T1 → Apply and run** copies the project's turns ratio, total inductance and schematic resistance once. Repeat after editing the windings. The template values, winding geometry, material and 50 A primary peak screening limit are examples. That limit is independent of the AC line RMS rating.

Use **Play** to move the shared cursor over computed samples. Click a trace to select a time. In a wide window, **Min. output** locates the deepest sampled dip and **T1 record peak** locates the highest primary peak. **Switching cycle** shows two repetitions of the selected local SPS solution. The secondary voltage is shown in secondary volts. The system trace does not resolve individual SiC commutations.

![Local DAB solution at the highest primary current peak](images/sst-bridge-en.png)

## What changes with link capacitance?

Run the 160 ms example, change only **Link C** and press F5. The second case reduces the twice-line-frequency link swing and the T1 peak. The load-step voltage dip changes very little.

| Link C | Link ripple, final 20 ms | Lowest LV voltage | T1 peak, final 20 ms | Highest T1 peak over 160 ms |
| --- | --- | --- | --- | --- |
| 160 µF | 508.93 V p-p | 1447.41 V at 61.72 ms | 58.07 A | 58.14 A at 122.57 ms |
| 320 µF | 252.82 V p-p | 1447.47 V at 61.72 ms | 48.94 A | 48.97 A at 122.62 ms |

The result cards use the final grid period, including internal integration boundaries. A sample-only calculation can miss a PWM-edge extremum. Energy residual and controller limit counts span the full record. The project limit is a display comparison and never trips the model.

## Reproduce and verify

Run from the repository root in a POSIX shell. The walkthrough requires a graphical session and a fresh output directory.

```sh
cargo build --locked -p wl-studio
target/debug/wl-engine < fixtures/sst/v1/case.json > target/sst-results.json
python3 -B tools/check_sst.py --engine target/debug/wl-engine
cargo run --locked -p wl-desktop --features walkthrough -- --walkthrough runs/sst-review --sst
python3 -B tools/check_sst.py --engine target/debug/wl-engine --csv runs/sst-review/sst-waveforms.csv
cargo run --locked -p wl-desktop --features walkthrough -- --walkthrough runs/sst-switches --sst-switches
python3 -B tools/check_sst_switches.py --engine target/debug/wl-engine --desktop runs/sst-switches
```

**SST input JSON** saves a `wl.sst.v1` request. **SST waveforms CSV** contains 16,001 rows for the default case, including the initial state. The engine returns `wl.sst-results.v1` with `source` set to `simulation`. Each following row closes one DAB interval, with a shorter final interval if needed.

| Columns | Meaning |
| --- | --- |
| `time_ms`, `grid_v`, `grid_a`, `link_v`, `output_v` | Instantaneous values at the interval end |
| `phase_deg`, `dab_peak_a`, `dab_rms_a` | Commanded phase and primary current for the interval |
| `grid_kw`, `dab_input_kw`, `dab_kw`, `load_kw`, `loss_kw` | Interval means for grid, DAB input and output, load, and modeled resistive losses |
| `afe_modulation`, `afe_limited`, `dab_limited` | Last AFE modulation command and controller saturation flags |

The switched CSV adds `primary_end_a`, the signed current at each boundary. This is also `switching.primary_a` in JSON. `switching.devices` holds Q1–Q12 energy and stress over the full record. The [switched checks](../tools/check_sst_switches.py) include leakage energy, gate interlock, voltage integrals for both inductors, device totals and per-turn CSV replay.

Additional requests to `wl-engine` use the same `input` object as the main run. Index 1 selects the interval ending at sample 1.

* `wl.sst-events.v1` takes `input`, `first` and `count` (1–256 cycles). The returned `events` include absolute `record_us`, local `time_us`, the two masks, four states and three differential bridge voltages.
* `wl.sst-field.v1` takes `input`, `cycle`, the `wl.window.v1` winding geometry as `window`, and foil AC `settings`. The result contains current decomposition, field grids, mesh metrics and per-turn copper loss. A winding ratio mismatch is rejected.

The [independent check](../tools/check_sst.py) tests energy balance, line volt-seconds, analytical load response, selected DAB cycles with decimal arithmetic, the no-step control case, alternate buses, doubled link capacitance and invalid input. It can compare each exported field with an engine rerun.

## 中文说明与适用范围

默认工况取图 2-1 的 1.1 kV 交流输入、2 kV 中间母线和 1.5 kV 输出。TI 参数表中的额定输入和母线则为 1 kV 与 2.2 kV。复现样机前应分别核实输入阻抗、变压器匝比、漏感、串联电阻、电容、控制参数、负载类型和对应实测波形。

「新建工程 → 快速创建 → 初始电路 → 50 kW 固态变压器 · 十二管」打开可编辑的固定拓扑。点选 Q1–Q12、T1、电容、负载等改参数，按 F5 复算。「门极时序 → 定位峰值」选择第 9252 周期，点击「T1 场分析」查看该周期的谐波和逐匝铜损。图示工况为 60 ms 时从 90 Ω 切到 45 Ω，电压跌落期间实际功率低于 50 kW。功率与母线统计取末个工频周期，器件应力统计覆盖全程。

示例使用 100 ns 死区、20 mΩ 导通电阻和 2.5 V 体二极管压降。周期平均模型与十二管模型对 320 µF 的原边电流峰值分别给出 48.97 A 和 52.66 A。工程上限 50 A 只用于筛选，不能替代器件额定值和保护整定。峰值周期的 H5 窗口直段铜损估计约 2.03 kW，明显高于当前串联电阻模型对应的约 121 W。绕组几何、频变阻抗和网格均需校准。这项局部损耗不与电路值叠加。

模型只覆盖正向单模块，假定两侧预充电、电网相位已知。未模拟冷启动、PLL 捕获、三相级联、磁饱和、开关寄生尖峰、反向恢复、采样通信延迟或保护动作。开关能量按用户提供的参考点单独估算，暂不反馈至电路。现有公开数据仅用于核对工况及波形特征，尚未完成实机标定。

Both models start with precharged buses and ideal grid synchronization. Reverse operation, cascaded balancing, startup, PLL acquisition, core saturation, parasitic ringing, reverse recovery, sensor and communication delays, and protection logic are outside the model. Hardware performance remains unverified.
