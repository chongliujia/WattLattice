# WattLattice desktop

## Start the workbench

Extract the whole archive and open the application for your operating system. Rust and Python are only needed for development.

| Platform | How to launch |
| --- | --- |
| Windows x64 | Double-click `wattlattice.exe` in the extracted folder. |
| Linux x64 | In the extracted directory run `./wattlattice` from a graphical X11 or Wayland session with OpenGL. |
| macOS | Open `WattLattice.app`. The local build is ad hoc signed and has not been notarized. |

The first launch uses English. Click **中文** in the top bar for Simplified Chinese. Click **EN** to switch back. The next launch uses the saved preference.

## Simulate one 50 kW SST cell

Choose **New project → Quick start → Initial circuit → 50 kW SST · 12 switches** or open `examples/50kw-switched.wlproj`. Click a device in **Power schematic** to edit it, then press F5. Use **Gate timing → Go to peak → T1 field** to examine the local winding field. **Use T1** copies the DAB project's ratio and series impedance once. The example assumes precharged buses, ideal grid synchronization and uncalibrated SiC parameters. The separate `50kw-bench.wlproj` uses published voltage and load conditions. `50kw.wlproj` uses a cycle-average DAB model.

## Start with a DAB operating point

Choose **New project → DAB design**. Select a winding preset and enter the target power, bus voltages and frequency. Review the phase shift and primary peak. Try **Apply turn count** if a suggestion appears. **Create** opens the project overview. Choose **Open schematic** to simulate. **Save draft** lets you keep an unreachable or over-limit point for further editing.

To change an existing DAB project, choose **Overview → Edit targets**. Compare the circuit including the external components with the transformer alone. Select **Apply targets** and open any workspace marked **Recalculate**. Undo restores the previous inputs. Save to keep the change.

## Keep a DAB sweep

Open **DAB sweep** and wait for the results. Choose **Datasets → Archive run** to keep every point in a local `.wldata` folder beside the saved project. Select a run and click **Verify files** or **Recompute**. **Copy folder** copies the path to the saved inputs, Parquet table and manifest. These operations leave the project unchanged.

## Try a full bridge

1. Open **Examples & templates → Full bridge** on the overview page, or open `examples/bridge-jitter.wlproj` with Ctrl+O or Cmd+O. The examples on macOS are inside `WattLattice.app/Contents/Resources/examples`. Save an editable copy outside the application bundle.
2. Press F5 to simulate, select **Live** and open **Trigger**. Select **Rising**, **I**, **0 A** and **Display persistence**. Select **Done**. Press Space to pause or resume.
3. Select **Window CSV** to save the current acquisition with absolute simulation times. All examples use simulated data without hardware calibration.

## Inspect a DAB transformer

Open `examples/dab-foil.wlproj`. In **AC Loss**, **Impedance feedback** solves for 100 kW with the winding impedance at each harmonic. Select **7** under **Max order** and press F5. Compare the peak and copper loss across cutoffs, then click a harmonic and open **Loss density**. Only the retained harmonics contribute to this peak. Use it for screening.

Open `examples/dab-thermal.wlproj` to inspect **Heat balance**. Set ambient temperature and three thermal resistances, then press F5. The chart shows solver iterations. The default cooling values are illustrative. The model estimates steady mean temperatures and uses fixed near-room N87 loss.

Open `examples/dab-heat.wlproj` to inspect **Temperature**. Hover over the winding or turn chart, switch on **Mesh** and export **Turn temperatures CSV**. The independent 2D cooling model uses illustrative parameters. Treat temperatures above 180 °C as out-of-range warnings.

Open `examples/turn-feedback.wlproj` and select **Convergence** to compare each foil’s mean temperature and loss with the first pass. Click a step to pin it. **Turn feedback CSV** exports each turn at every iteration. Use **Temperature** for the final field. The example uses illustrative cooling and one conductivity per foil.

Open `examples/transient.wlproj` to follow the load change from 50 to 100 kW in **Thermal trace**. Select a time step, then choose **Temperature → Play maps**. Use **Time CSV** for energy balance and **Turns CSV** for the per-turn history.

Open `examples/assembly.wlproj` for a 25 to 50 kW load step with **Core & insulation** enabled. In **Materials** click the section to inspect turn and layer gaps. In **Thermal trace** compare the foil and core hot spots. Positive **Window to core** means heat enters the equivalent ferrite frame. Turn off **Transient heat** and press F5 for steady temperatures. The example uses uniform N87 loss and illustrative insulation properties.

Open `examples/local-loss.wlproj` to switch between **Specific loss** and **Flux density**. On the lower map the circle marks the peak source cell and the diamond marks the hottest core node. Select a step in **Thermal trace** and return to **Core loss** to check both temperatures. **Core loss CSV** exports the magnetic triangles.

Select **Overview → DAB gap example** to run the 15 kW comparison. Click a bar to pin a turn. Switch **H1 / H3** to inspect the field at each frequency. The bars sum all orders. Change **Core air gap** and press F5 to compare again. Use **Turn loss CSV** for individual foils and **Harmonics CSV** for each frequency.

Open `examples/fringing.wlproj`. Under **Gap fringing**, switch between **Gapped** and **Ungapped** at equal RMS flux. Hover over a bar and use **Gap turns CSV** to export the per-turn differences. Keep these no-load results separate from the loaded DAB loss.

The [repository](https://github.com/chongliujia/WattLattice) includes build instructions, solver validation and scripts to check the exported data.

## 中文快速入门

在「新建工程 → 快速创建 → 初始电路」选「50 kW 固态变压器 · 十二管」，或打开 `examples/50kw-switched.wlproj`。在「功率原理图」点选器件修改参数，按 F5。点击「门极时序 → 定位峰值 → T1 场分析」查看峰值周期对应的铜箔场。需要复制当前 DAB 的匝比与串联参数时，点「导入 T1」。预充电、理想同步和器件参数均为试算条件。另有 `50kw-bench.wlproj` 公开工况与 `50kw.wlproj` 周期平均模型。

在「新建工程 → DAB 设计向导」选择绕组方案，输入功率、电压与频率，查看移相角与原边峰值。出现匝数建议时可点击「采用建议匝数」复算。创建后从总览点击「打开原理图」运行仿真。目标不可达或峰值超限时可保存草稿。

在已有 DAB 工程中选择「工程总览 → 编辑工况」，对比计入外接元件的电路与变压器单独工作时的电流。点击「应用工况」后打开标有「需复算」的工作区。可一步撤销，保存后才写入工程文件。

打开「工况扫描」，待求解完成后点「数据集 → 归档扫描」。结果默认写入工程旁的 `.wldata` 目录。选中记录后可「校验文件」或「复算核对」，「复制目录」会复制该次归档的路径。这些操作均不修改工程。

完整解压后，在 Windows 双击 `wattlattice.exe`，Linux 桌面终端运行 `./wattlattice`，macOS 打开 `WattLattice.app`。首次启动默认英文，点击右上角 **中文** 切换，程序会记住语言。

在工程总览选择「全桥逆变器」，或打开示例 `examples/bridge-jitter.wlproj`。按 F5 求解，选择「连续 → 触发 → 上升沿」，选电流 I、0 A 和「保留余辉」，点「完成」。空格暂停或继续。「窗口 CSV」保存本次采集。示例均为未经实测标定的仿真数据。

打开 `examples/dab-foil.wlproj`，在「交流铜损」中将最高阶改成 7，按 F5。程序会按各次谐波的绕组阻抗重新求解 100 kW 工作点。对比不同阶次的峰值和铜损，点击某一阶，再切到「损耗密度」检查热点。带限峰值仅供初筛。

打开 `examples/dab-thermal.wlproj`，在「热平衡」查看热流。修改环境温度和三条路径的热阻后按 F5。曲线按求解轮次绘制。默认散热条件仅作演示，结果为稳态平均温度，N87 铁损采用近室温固定估算。

打开 `examples/dab-heat.wlproj`，在「温度场」悬停查看铜箔热点与各匝温度，勾选「网格」后可检查单元划分。点「逐匝温度 CSV」导出。二维散热模型使用独立的示例参数，超过 180 °C 时仅作超范围警示。

打开 `examples/turn-feedback.wlproj`，在「逐匝收敛」点选迭代步，对照首轮查看各匝温度与铜损。「逐匝迭代 CSV」可保存每轮的逐匝记录。点击「温度场」查看最终结果。每匝按均温更新电导率，散热参数仅作示例。

打开 `examples/transient.wlproj`，在「热响应」查看 50 kW 升至 100 kW 的过程。选定时间步，点击「温度场 → 回放热场」。用「瞬态 CSV」核对能量平衡，用「逐匝时序 CSV」查看分匝数据。

打开 `examples/assembly.wlproj`，查看 25 kW 升至 50 kW 的「磁芯与绝缘」示例。在「材料分区」点击剖面检查匝间与层间绝缘，在「热响应」对比铜箔与磁芯热点。「窗口至磁芯」为正表示热量流入等效磁芯框。关闭「瞬态热仿真」按 F5 查看稳态。示例采用均匀分布的 N87 铁损，绝缘参数未经实测校准。

打开 `examples/local-loss.wlproj`，切换「比损耗」和「磁密」。下图圆圈标出热源最强的单元，菱形标出磁芯最高温度节点。在「热响应」选中时间步，返回「局部铁损」对比两处温度。「局部铁损 CSV」按三角形导出结果。

点击「工程总览 → 带载气隙示例」自动运行 15 kW 对照。点击柱子固定一匝，切换 H1 和 H3 查看不同频率的场图，柱状图显示各阶合计。修改「磁芯气隙」后按 F5 复算。可分别导出「带载逐匝 CSV」和「带载谐波 CSV」。

打开 `examples/fringing.wlproj`，在「气隙边缘场」中切换「有气隙」和「无气隙」，比较相同磁密下的空载损耗。悬停查看逐匝差异，点击「气隙逐匝 CSV」导出。空载对照结果不与带载 DAB 铜损相加。

[中文操作手册](README.zh-CN.md)
