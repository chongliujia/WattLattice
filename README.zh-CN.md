# WattLattice

[English](README.md) · **简体中文**

面向大功率中频变压器和固态变压器（SST）的 Rust 电力电子研发工作台。可以从原理图求解开关瞬态，也可以从绕组几何出发，用自研二维有限元求解器计算漏感，再用 DAB 稳态电流评估铜箔绕组的逐匝交流损耗。在「交流铜损」页还可以用各次谐波的绕组阻抗，重新求解指定输出功率下的 DAB 移相角和电流。

![工程总览，当前工程的 DAB 原理图与中频变压器三维装配](docs/images/overview-zh.png)

[桌面操作手册](desktop/README.md) · [物理模型与验证](docs/validation.md) · [示例工程](fixtures/circuit/bridge-turnoff.wlproj) · [跨平台构建](.github/workflows/desktop.yml)

## 下载桌面程序

登录 GitHub，在[桌面构建记录](https://github.com/chongliujia/WattLattice/actions/workflows/desktop.yml)选择一次成功的构建。在页面下方 **Artifacts** 中下载对应平台的程序。解压外层 ZIP 后，再解压下面的应用包。包旁附有 SHA-256 校验文件，包内含快速入门和示例工程。`WattLattice-Validation` 单独存放 Linux 测试数据及截图。

| 系统 | 应用包 | 启动方式 |
| --- | --- | --- |
| Windows x64 | `WattLattice-Windows-x64.zip` | 双击 `wattlattice.exe` |
| Linux x64 | `WattLattice-Linux-x64.tar.gz` | 在解压目录运行 `./wattlattice`，需要 X11 或 Wayland 图形环境及 OpenGL |
| macOS | `WattLattice-macOS-*.zip` | 打开 `WattLattice.app`，使用本地临时签名，未经公证 |

## 从源码启动 Rust 桌面工作台

Windows、Linux 和 macOS 共用 [eframe / egui 界面](desktop/src/main.rs)。安装 rustup，在仓库根目录执行下列命令。仓库固定 Rust 1.89.0，首次构建需要下载工具链和依赖。桌面程序在本机运行，Python 仅用于下面的复算、打包和报告脚本。

```sh
cargo run --locked -p wl-desktop
```

开发构建保留桌面界面的调试能力，并单独优化数值计算。命令末尾加上 `-- fixtures/ac/dab-foil.wlproj` 可直接打开铜箔变压器算例。

- **切换语言**　首次启动默认英文。点击右上角 **中文** 切换到简体中文，点击 **EN** 切回英文。下次启动沿用选择，语言偏好独立于工程文件。
- **新建工程**　从「工程总览」按 Ctrl / Cmd + N，选择名称、目录和初始电路。点击「创建工程」生成 `.wlproj`。可以从空白图开始，也可以选择 DAB、Buck、Boost、全桥逆变、LLC、串联 RLC 或 50 kW 固态变压器。
- **试算变压器**　点击「工程总览 → 带载气隙示例」，自动打开独立副本并运行 [15 kW 对照](#总铜损下降时单匝损耗会升高吗)。
- **运行仿真**　在「电力电子」选中元件修改参数，按 F5。点击「示波器」看单次记录，按空格定格。「全览」立即显示完整记录，「循环」重复同一批样本。
- **切换工作区**　Ctrl / Cmd + 1、2、3、4 分别进入工程总览、电路、磁件设计和 SST。首次默认字号 13 px，可在「磁件设计 → 视图」调整，新工程沿用当前字号。重开时恢复已保存的工作区。在「求解任务」中保存的工程会回到总览，任务历史只保留在当前会话。

## 仿真 50 kW 固态变压器单模块

选择「新建工程 → 快速创建 → 初始电路 → 50 kW 固态变压器 · 十二管」，或打开[十二管示例](fixtures/sst/v1/50kw-switched.wlproj)。点选 Q1–Q12、T1、母线电容或负载即可改参数，按 F5 复算。单相有源整流、2 kV 母线、DAB 隔离级与 1.5 kV 输出联合求解。60 ms 时电阻负载从额定 25 kW 切到 50 kW。

![十二管 SST 功率原理图与 Q5 互补门极时序](docs/images/sst-editor-zh.png)

点击「门极时序 → 定位峰值」，检查[十二路门极、二极管续流、桥压与 T1 原边电流](docs/images/sst-gates-zh.png)。进入「T1 场分析」，查看[所选周期的二维铜箔场与逐匝损耗](docs/images/sst-field-zh.png)。场分析保留电路原有阻抗。「SiC 器件」可逐管查看导通损耗、电流和阻断电压。各页可导出 CSV。

将母线电容改为 320 µF 后，[周期平均模型](fixtures/sst/v1/50kw.wlproj)给出的全程原边峰值为 48.97 A，十二管模型为 52.66 A。两者对示例工程 50 A 筛选值给出了不同判断。详见[模型假设与校验](docs/sst.md)及[公开测试条件算例](fixtures/sst/v1/50kw-bench.wlproj)。

## 从目标工况创建 DAB 工程

进入「新建工程 → DAB 设计向导」，选择 100 kW 双层绕组或 15 kW 交错绕组。可修改两侧电压、目标功率、开关频率、原副边匝数、原边峰值上限和外接电感。同一次新建过程中，切换两组方案会保留各自的输入。

![DAB 设计向导中的工作点预览和副边匝数建议](docs/images/wizard-zh.png)

预览采用与电路页一致的漏感有限元和单移相模型。在 100 kW 示例中，原边 20 匝、副边 10 匝时原边电流有效值为 172.78 A。将副边改为 8 匝，复算得到 140.32 A。点击「采用建议匝数」可更新预览，也可以恢复原匝数。「创建工程」保存当前参数并回到总览，点击「打开原理图」运行仿真。

目标功率不可达或原边峰值超过限制时，按钮变为「保存草稿」。超出 N87 铁损拟合范围会单独提示。向导只筛选少量整数匝数，交流铜损、温升和磁芯工作范围需要分别复核。

### 修改已有工程的工况

在 DAB 工程里选择「工程总览 → 编辑工况」，对照当前值和新值。「电力电子」计入折算到原边的外接电感与电阻，「磁件设计」只使用变压器漏感。手动移相模式下，电路按指定角度运行，磁件仍按目标功率求解。下方会说明交流铜损使用哪组输入。

![将 DAB 工程从 12 kW 改到 10 kW，比较电路与磁件的原边电流](docs/images/targets-zh.png)

在图中的 10 kW 仿真里，变压器漏感为 0.806 µH。串入 5 µH 外接电感后，原边峰值从 521.48 A 降到 95.15 A。两列都按 260 A 限值判断。点击「应用工况」保留原理图、绕组和对比基准。打开标有「需复算」的工作区可刷新结果。一次撤销即可恢复全部输入，保存后才会更新工程文件。

## 试跑全桥逆变器

选择「电力电子 → 电路模板 → 全桥逆变器」，按 F5，点击「连续」。这个例子用 400 V、20 kHz 全桥驱动串联的 120 µH 电感和 8 Ω 电阻。第一屏从左向右填充，之后网格固定，波形向左滚动。原理图上的门极指令与示波器读数使用同一仿真时刻。

<details>
<summary>查看连续采集录屏，含合成测量噪声</summary>

![全桥门极指令与三路示波器波形随连续求解同步更新](docs/images/full-bridge-scope.gif)

</details>

### 比较相邻开关周期

1. 打开[带周期抖动的全桥工程](fixtures/circuit/bridge-jitter.wlproj)，或把「周期抖动上限」设为 **1000 ns**，种子设为 **42**。关闭合成噪声，按 F5 后进入「连续」。
2. 点击「触发」，选择电感电流 **I** 和 **上升沿**，电平设为 **0 A**。也可选下降沿，或对电压通道 V1、V2 设置以伏为单位的阈值。
3. 勾选「保留余辉」，点「完成」。等到显示「已触发」后按空格定格。竖虚线对应触发时刻，横虚线标记触发电平。左侧保留 20% 的预触发记录。300 µs 的窗口可查看过零前 60 µs 和过零后 240 µs。
4. 「窗口 CSV」会暂停采集，只导出最新一帧，保留绝对仿真时间。最多六帧历史余辉只用于对照。选择「触发 → 自由滚动 → 完成」，如已暂停，再点「继续」。触发和余辉设置只在本次采集期间有效，PWM 抖动参数随工程保存。

![L1 电流上升沿触发，20% 预触发与六帧余辉，右侧为 PWM 参数](docs/images/trigger-zh.png)

抖动改变求解器中的开关时刻。上限 J 可设为标称周期 T 的 0 至 10%，零表示关闭。所有开关共用时钟，首个周期边界固定，其后每个边界相对理想时刻偏移不超过 ±J/2。相邻周期的误差有关联，实际周期位于 T ± J，长期相位偏移有界。本例允许 49–51 µs 的周期，死区保持 500 ns。末周期统计仍采用标称周期长度。[模型和复核方法](docs/validation.md#19-pwm-周期抖动与边沿触发)

| 想检查什么 | 操作与数据范围 |
| --- | --- |
| 启动到稳态的变化 | 在 MNA 瞬态电路中点「连续」，分段延续电感电流、电容电压与 PWM 相位。时间下拉框改变每屏跨度。1× 约 5 秒扫完一屏，显示速度与物理时间分开。 |
| 噪声和原始信号的区别 | 打开「噪声设置」，应用后切换「原始」「含噪」「噪声分量」。合成测量保留种子，不反馈到电路。 |
| 关断过冲 | 打开[寄生参数示例](fixtures/circuit/bridge-turnoff.wlproj)，展开示波器并点两次「下一沿」。在 25 µs 附近观察 Q1 电压。此例关闭合成噪声，振荡来自固定 Coss 和母排串联电感、电阻。 |
| 频率成分 | 在「频谱」选择通道。FFT 使用单次仿真的完整记录。EMI 初筛只查看 150 kHz 到 30 MHz 中采样带宽允许的部分，不能用于合规判定。 |

可直接从命令行打开关断示例。

```sh
cargo run --locked --release -p wl-desktop -- fixtures/circuit/bridge-turnoff.wlproj
```

## 从绕组到电路

![磁件工作区中的变压器装配、绕组参数和 DAB 原边电流](docs/images/magnetics-zh.png)

<details>
<summary>查看 N87 磁芯截面的非线性有限元结果</summary>

在「磁件设计」选择「磁芯截面」可以查看磁通线、磁通密度色标和 Newton 迭代残差。此例使用内置工程的磁通约束边界。

![N87 磁芯的二维静磁场、磁通线与材料参数](docs/images/core-zh.png)

</details>

| 工作区 | 可完成的试验 |
| --- | --- |
| 磁件设计 | 编辑 2–8 层绕组和交错顺序，调整匝数、层厚、间距。查看三维装配、网格、漏磁场、磁芯截面和 N87 非线性静磁场，导出分组 OBJ。 |
| 电力电子 | 用改进节点分析法（MNA）求解分立开关电路，配置互补 PWM、死区、寄生参数和三路探头。DAB 单移相稳态、串联 RLC 阶跃另有专用模型。 |
| DAB 工况扫描 | 组合输入电压、输出电压、频率与功率或移相角，最多 4096 个工况。查看电流裕量和 ZVS 初筛，把选中点应用到电路。[验证方法](docs/validation.md#15-dab-多工况扫描) |
| 交流铜损 | 两侧均为铜箔时，按正弦激励或 DAB 电流谐波求解二维交流场，查看电流密度、损耗和逐匝结果。目标功率模式与电路共享外接串联电感和电阻。 |
| 自动迭代与验证 | 本地高斯过程提出绕组间距候选，逐个复算 FEM 与 DAB。「求解任务」记录网格和 Newton 迭代。可用两组文献几何和独立的 324 点矩阵对照。 |

### DAB 原边电流会超限吗？

用当前源码构建的程序打开 [100 kW 铜箔变压器工程](fixtures/ac/dab-foil.wlproj)。也可以在自己的铜箔工程里进入「交流铜损」，勾选「频变阻抗耦合」并按 **F5**。此选项默认关闭，已发布的 v0.1.0-alpha 尚未包含该功能。

![DAB 原边电流、分次绕组阻抗和不同截断阶次下的峰值对比](docs/images/coupled-zh.png)

这个算例把限值设为 **260 A**。只计 1、3、5 次谐波时，峰值为 **261.42 A**。将最高阶改为 **7** 并重新求解，峰值降到 **258.20 A**，窗口直段铜损却从 **20.31 kW** 升至 **21.42 kW**。右侧每一行都按相同输出功率独立求解。截断阶次会改变超限判断，带限峰值只能用于初筛。

虚线是恒参时域基准，两条曲线的差异包含谐波截断误差。点击表中某一阶，切换到「损耗密度」即可定位损耗集中的铜箔。点击「功率扫描」可以在相同的电压、频率和功率网格中对比两种模型。原理图波形和 ZVS 初筛仍使用恒参模型。

### 比较变压器在不同负载下的表现

从上面的算例进入「功率扫描」，也可以在 DAB 目标功率模式下进入「工况扫描」，勾选「计算频变铜损」并按 **F5**。切换输入电压、输出电压和开关频率，点击曲线或表格选中工况。「应用到交流铜损」会带入该点参数，方便查看逐匝场图。Ctrl+Z 或 Cmd+Z 可撤销。

![DAB 多工况下的原边峰值、铜损曲线及截断阶次敏感点](docs/images/foil-sweep-zh.png)

按默认 5 次谐波截断，270 个工况中有 222 个能达到目标功率，其中 86 个的带限峰值超过 260 A。图上的菱形标出 25 个会随截断阶次改变超限判断的点。「工况结果 CSV」分列保留恒参与频变阻抗模型的结果。[扫描验证方法](docs/validation.md#21-dab-铜损工况扫描)

### 绕组温度如何改变 DAB 工作点？

用开发版打开 [100 kW 电热工程](fixtures/ac/dab-thermal.wlproj)，或在「交流铜损」勾选「电热迭代」并按 **F5**。每轮按铜温更新电导率，重算各阶交流场，再按相同输出功率求移相角。「热平衡」上方显示稳态热流，悬停下方曲线或表格可查看该轮结果。

![绕组与磁芯的稳态热流、迭代曲线和初始与稳态铜损分解](docs/images/thermal-zh.png)

在 25 °C 环境和示例热阻下，P-S 绕组经过 5 轮迭代得到绕组平均温度 **93.83 °C**、磁芯平均温度 **77.73 °C**。均匀电流损耗从 269 W 升至 339 W，附加铜损下降更多，窗口铜损合计从 20.15 kW 降至 18.01 kW。计至 5 次谐波时，峰值仍超过 260 A。

[六组对照算例](tools/thermal_study.py)比较 P-S、P-S-P 和另加理想串联电感的 P-S-P 在两种截止阶次下的表现。以下命令将可编辑工程、求解输入和 CSV 写到新目录。

```sh
cargo build --locked -p wl-studio --bin wl-engine
python3 -B tools/thermal_study.py runs/thermal-study
```

热阻未经标定，N87 铁损固定采用近室温估算。结果为**稳态节点平均温度**，未包含绕组端部和外接元件发热，不能用于预测热点或升温时间。详见[热平衡方程和对照结果](docs/validation.md#22-双节点电热迭代)。

### 哪一匝温度最高？

打开 [100 kW 交错绕组工程](fixtures/ac/dab-heat.wlproj)，或在「交流铜损」勾选「二维温度场」后按 **F5**。悬停在截面上可读出坐标、温度和热源密度，悬停在下方图表可同时对比每匝的平均温度、峰值与铜损。勾选「网格」查看局部细分，点「逐匝温度 CSV」保存结果。固定铜温和正弦激励也能使用此功能。

![铜箔温度场、热点定位和逐匝温度与损耗联动](docs/images/heat-zh.png)

算例采用 P-S-P 交错绕组、理想串联电感 5 µH，谐波计至 7 次。4,567 W 铜损映射到 51,352 个热单元。最高温度出现在**副边第 9 匝**，估算值 **198.45 °C 已超过铜电导率模型的 180 °C 范围**，仅作警示。电磁场采用双节点网络算得的铜温 42.46 °C。二维热场使用独立的四边换热条件，局部温度未反馈到电磁场。

构建 `wl-engine` 后，用 `python3 -B tools/check_heat.py --coarse` 核对两档网格。用 `python3 -B tools/thermal_study.py runs/heat-study --heat` 导出六组二维热场及 180 条带超范围标记的逐匝温度记录。详见[模型与验证](docs/validation.md#23-二维稳态导热有限元)。

### 各匝温度不同，铜损会怎么变？

打开 [100 kW 逐匝反馈工程](fixtures/ac/turn-feedback.wlproj)，或在「交流铜损」开启「二维温度场」和「逐匝电热反馈」后按 **F5**。每完成一轮，图表就会更新。求解结束后点「逐匝收敛」，选中一轮与首轮对比，悬停查看原副边匝号、全局匝号和铜损。「逐匝迭代 CSV」保存全程记录，「温度场」下的「逐匝温度 CSV」保存最终状态。

![逐匝电磁热迭代的双收敛判据、各匝平均温度和铜损分解](docs/images/turn-convergence-zh.png)

新示例的绝缘区导热系数取 **4 W/(m·K)**，上一个示例取 2 W/(m·K)。在新示例内保持输出 100 kW，按各匝平均温度分别更新 30 个电导率，重算各阶场和 DAB 移相角。5 轮后，**副边第 9 匝**的热点从首轮的 **126.63 °C 降至 118.40 °C**。均匀电流损耗增加约 77 W，交流附加损耗减少约 473 W，总铜损减少约 **396 W**。这一变化方向只适用于该结构和工况。

每匝内部共用一个电导率，模型未计磁芯发热和端部效应。构建 `wl-engine` 后运行 `python3 -B tools/check_turn_feedback.py` 可核对[算例](fixtures/ac/turn-feedback.json)及首末轮结果。详见[收敛判据、网格对照与数据格式](docs/validation.md#24-逐匝电磁热双向耦合)。

### 负载突变后，绕组升温有多快？

打开 [50 kW 升至 100 kW 的瞬态工程](fixtures/ac/transient.wlproj)。也可以在「交流铜损」依次开启「二维温度场」「逐匝电热反馈」「瞬态热仿真」，按 **F5**。每个时间步收敛后，「热响应」会更新曲线。选中一行后切到「温度场」，点击「回放热场」就能用统一色标查看各步的实际计算结果。

![120 秒内的负载阶跃、绕组温度、边界散热、储热功率与时序表](docs/images/transient-zh.png)

从 25 °C 冷启动，50 kW 运行到 **30 秒**时热点为 **42.70 °C**。随后升至 100 kW，到 **120 秒**时热点为 **106.47 °C**，窗口仍以约 148 W 的速率储热。快速示例只计基波和 3 次谐波。在相同的细网格上将截止阶次从 3 提至 7，末温估计增加 9.77 K。示例热容和散热条件未经标定。

「瞬态 CSV」导出 12 条时间记录，「逐匝时序 CSV」导出 360 条分匝记录。构建 `wl-engine` 后运行 `python3 -B tools/check_transient.py --compare runs/time-profiles`，可生成[四组负载、网格和谐波对照数据](tools/check_transient.py)。详见[时间积分与验证](docs/validation.md#25-瞬态电磁热仿真)。

### 绕组有多少热量传给磁芯？

打开 [25 kW 升至 50 kW 的示例工程](fixtures/ac/assembly.wlproj)，在「交流铜损」查看「磁芯与绝缘」。点击「材料分区」的截面可以固定探针，用下方放大图检查薄绝缘层。「材料 CSV」导出五个分区的体积和热物性。

![磁芯框、窗口填充、铜箔、匝间和层间绝缘的截面与局部放大图](docs/images/materials-zh.png)

**120 秒**时，铜箔热点为 **67.12 °C**，磁芯热点为 **50.63 °C**。此时窗口向磁芯净传热 **957 W**，磁芯自身发热 **6.03 W**。关闭「瞬态热仿真」再按 **F5**，可看到 50 kW 稳态下的两个热点分别达到 **79.31 °C** 和 **59.89 °C**。

<details>
<summary>查看两个热点的温升曲线与热量收支</summary>

![负载阶跃下的铜箔与磁芯温度、总热源、散热功率及储热功率](docs/images/assembly-zh.png)

</details>

示例将固定的 N87 铁损均匀分布在等体积磁芯框内，假设界面理想接触，换热参数仅供初筛。快速算例保留基波和三次谐波，在相同网格上再加入五次和七次谐波，末步铜箔热点升高 **4.73 K**。构建 `wl-engine` 后，运行 `python3 -B tools/check_assembly.py --compare runs/assembly-study --refine --bundle` 可生成 `WattLattice-assembly.zip`，包含工程、场数据和对照表。详见[建模假设与验证](docs/validation.md#26-磁芯与多材料导热)。

### 磁芯哪里发热最强，哪里温度最高？

打开 [N87 局部铁损工程](fixtures/ac/local-loss.wlproj)，在「局部铁损」上图切换「比损耗」和「磁密」。下图显示映射到等效热框的发热密度，圆圈标记热源最强的单元中心，菱形标记磁芯最高温度节点。在「热响应」中选定时刻后返回此页，可以比较两处的温度。

![上图为各磁芯单元的比损耗，下图为热框的发热密度和温度热点标记](docs/images/local-loss-zh.png)

第 120 秒时，最强热源单元中心为 **38.17 °C**，磁芯最热节点为 **55.17 °C**。绕组向磁芯传递的热量也影响温度分布。在同一工程中，局部积分铁损为 **6.1130 W**，均匀磁密估算为 **6.3551 W**。本例与上例的截面积、质量不同。局部铁损要求无气隙圆角矩形磁芯，每个三角形的磁密都要落在 15–60 mT 内。

「局部铁损 CSV」按三角形导出。构建 `wl-engine` 后，运行 `python3 -B tools/check_local_loss.py --compare runs/local-study --bundle` 可生成[均匀模型与两档磁芯网格的对照数据](tools/check_local_loss.py)。详见[铁损计算与映射验证](docs/validation.md#27-局部铁损与热源映射)。

### 总铜损下降时，单匝损耗会升高吗？

点击「工程总览 → 带载气隙示例」，或打开 [15 kW 工程](fixtures/ac/loaded-gap.wlproj)。求解器分别调整两组磁芯的移相角，使输出功率相同。开 1 mm 气隙后，仿真的直段总铜损从 **144.01 W 降至 140.36 W**，最靠近气隙的原边 **P12** 却从 **0.95 W 升至 1.70 W**。

![带载气隙对照，总铜损下降，柱状图突出显示损耗增加最多的 P12](docs/images/loaded-gap-zh.png)

- 点击柱子固定一匝，切换「有气隙 / 无气隙」或「H1 / H3」查看场图，再次点击解除固定。柱状图始终汇总全部已求解阶次。
- 修改目标功率或磁芯气隙，核对变化后按 **F5**，也可以点击「撤销修改」逐步退回。「带载逐匝 CSV」导出各匝合计，「带载谐波 CSV」分频率导出工作点。
- 示例采用固定铜温的二维线性模型，只取基波和三次谐波，未计铁损、饱和与端部效应。构建 `wl-engine` 后，运行 `python3 -B tools/check_loaded_gap.py --bundle` 复核两个端口并生成 `WattLattice-loaded-gap.zip`，包含场数据、两张 CSV 表和校验值。[模型与验证](docs/validation.md#29-等功率带载气隙对照)

### 哪一匝对磁芯气隙最敏感？

打开[气隙对照工程](fixtures/ac/fringing.wlproj)，进入「交流铜损 → 气隙边缘场」。切换「有气隙」和「无气隙」，两幅图共用色标。悬停在柱状图上可定位对应铜箔，点击「气隙逐匝 CSV」导出各匝涡流损耗的有符号增量。

![50 kHz 下的气隙边缘磁场和 18 匝铜箔的涡流损耗变化](docs/images/fringing-zh.png)

副边开路、基波磁密保持 **53.07 mT RMS** 时，右柱开 **1 mm** 气隙使 150 mm 直段的仿真涡流损耗增加 **2.219 W**。离气隙最近的 P12 贡献了增量的 **56.7%**。对照结果包含励磁电流变化，请与带载 DAB 铜损分开使用。

模型采用线性直角磁芯和有限外部空气域。构建 `wl-engine` 后，运行 `python3 -B tools/check_fringing.py --sensitivity --bundle` 可复核场数据并生成 `WattLattice-fringing.zip`，包含五档气隙的 90 条逐匝记录。[模型假设、网格检查与导出格式](docs/validation.md#28-气隙边缘场与空载涡流损耗)。

## 归档 DAB 工况扫描

在 DAB 工程打开「工况扫描」，求解完成后点击「数据集 → 归档扫描」。默认保存在工程文件旁，例如 `DAB study.wlproj` 对应 `DAB study.wldata`。即使界面只显示筛选结果，归档也会保留全部工况，包括峰值超限和未找到移相解的点。

![12 kW 工程的 270 个工况已用归档输入复算，结果一致](docs/images/dataset-zh.png)

选中历史记录，点击「校验文件」检查归档完整性和表结构，点击「复算核对」用当前求解器逐列比较。两个操作都保留当前工程的编辑状态。数据标记为仿真，仅保存在本机。[数据集指南](docs/datasets.md)介绍了 Parquet 字段、命令行、Python 核对和索引恢复。

```sh
cargo run --locked -p wl-cli -- dataset create fixtures/dab/v1/operating.json --out runs/example.wldata
cargo run --locked -p wl-cli -- dataset list runs/example.wldata
```

这份 100 kW 算例中，143 个工况的原边峰值在限值内，94 个超限，33 个未找到移相解。

## 生成示波器数据集

需要图形会话和 Python 3.10+。下面的走查在独立目录新建、保存和重开示例工程，模拟点击并导出数据。每次运行请使用新的目录名。

```sh
cargo build --locked --release -p wl-studio --bin wl-engine
cargo run --locked --release -p wl-desktop --features walkthrough -- --walkthrough runs/user-test
python3 -B tools/check_acquisition.py runs/user-test --extended --bundle
python3 -B tools/check_trigger.py runs/user-test --bundle
```

生成的 `runs/user-test/WattLattice-acquisition.zip` 含两个工程、五份 CSV、说明和可独立运行的复核脚本。时域单位为 µs、A、V。下表区分各数据源。

| 文件 | 内容 |
| --- | --- |
| `inverter-raw.csv` | 全桥单次仿真，开关沿同一时刻可有左、右两行 |
| `scope-measurement.csv` | 同一时间网格上的干净采样与合成测量，含种子和噪声设置 |
| `scope-stream.csv` | 连续模式按「窗口 CSV」定格的当前数据源，使用绝对仿真时间 |
| `scope-spectrum.csv` | 单次含噪记录的 L1 电压正频率谱线，含 RMS、分辨率与窗函数 |
| `turnoff.csv` | 关闭合成测量的寄生参数算例，依次为 L1 电流、Q1 电压和 V1 外部端口电压 |

`WattLattice-trigger.zip` 另含周期抖动工程、单次仿真 `jitter-raw.csv`、电流过零的两份触发记录 `trigger-rise.csv` 和 `trigger-fall.csv`。复核脚本根据种子重建门极时刻，检查死区、电路方程和触发位置。

训练、验证与测试集应按独立工况划分，避免同一记录的相邻样本或不同噪声版本跨集合。所有示例均为仿真或合成测量，未经样机标定。公开发布前需确认数据来源和许可。详见[采样与频谱验证](docs/validation.md#18-连续采集寄生参数与频谱)。

## 复算电路与示波器数据

在图形会话中运行以下命令生成默认算例、截图和三组数据包。脚本只校验内置工况。自定义电路可用「电力电子 → 导出 → 电路算例 JSON」保存输入，替换下方 `wl-engine` 命令的输入文件。

```sh
cargo run --locked --release -p wl-desktop -- --smoke runs/screens
python3 tools/check_desktop.py runs/screens --bundle
cargo run --locked --release -p wl-studio --bin wl-engine < runs/screens/circuit-dab-input.json > runs/screens/dab-recomputed.json
python3 tools/check_circuit.py runs/screens --bundle
python3 tools/check_switched.py runs/screens --bundle
```

`WattLattice-core-data.zip` 包含工程、场解、OBJ、CSV 和校验清单。`WattLattice-circuit-data.zip` 含 DAB 和 RLC 两份可编辑工程、算例与结果 JSON、波形 CSV、复核脚本和校验清单。另一个文件 `WattLattice-switched-data.zip` 包含 Buck、Boost、全桥逆变及 LLC 四组零初值启动仿真。三组均为合成数据，尚无样机校准。模型细节见[验证说明第 11、12 节](docs/validation.md)。

## 独立复算交流场

在支持重定向的终端执行下列命令。输入是[铜箔窗口及 DAB 参数](fixtures/ac/foil.json)，结果包含分次电流、折算至原边的阻抗参数、逐匝损耗和单元场量。要单独比较布置，可将 `settings.dab` 设为 `false` 并指定原边正弦电流有效值 `sine_rms_a`，频率仍使用 `window.dab.frequency_hz`。

```sh
cargo run --locked --release -p wl-studio --bin wl-engine < fixtures/ac/foil.json > ac-results.json
cargo test --release --locked -p wl-solver --test foil -- --nocapture
```

生成上面的桌面示例后，运行 `python3 tools/foil_study.py runs/screens` 可在 `runs/screens/foil-study` 复现三种层序、五个频率的正弦对照。用 `python3 tools/dab_study.py runs/screens` 可在 `runs/screens/dab-study` 比较 6 组 100 kW DAB 工况，含匹配总串联电感的交错绕组。模型假设和解析验证见[验证说明第 10 节](docs/validation.md)。

### 复算频变阻抗耦合并生成数据集

对 `wl.ac-foil.v1` 输入，同时开启 `settings.dab` 和 `settings.coupled` 即可启用耦合。下列命令无需图形界面，可生成 6 个仿真工况，独立核对单元场和功率平衡，并验证无法达到 1 MW 时的处理。

```sh
cargo build --locked --release -p wl-studio --bin wl-engine
python3 -B tools/check_coupled.py runs/coupled-study --bundle
```

`runs/coupled-study/WattLattice-coupled.zip` 包含输入文件、工作点表、分次谐波表、逐匝损耗表、校验清单和复算脚本。详见[频变阻抗耦合验证](docs/validation.md#20-dab-频变阻抗耦合)。

## 在命令行复现并生成报告

需要 Rust 1.89.0（由 rustup 读取 `rust-toolchain.toml`）和 Python 3.10+ 标准库。首次在有网络的环境中准备好工具链和依赖。已有缓存时可跳过第一条命令。

```sh
cargo fetch --locked
python3 tools/reproduce.py runs/demo
```

用浏览器打开 `runs/demo/report.html`，无需启动服务器。选择绕组间距，查看对应的磁场、电流波形和峰值裕量。另有两台文献样机的数值对照，以及 324 个 DAB 工况的筛选表。报告内嵌四组固定算例的结果，只回放已求解的数据。再次运行请给出新目录名。

### 历史 HTML 回放版

同一目录下的 `studio.html` 是中文回放版。旧算例可用 `python3 tools/studio.py runs/demo` 单独生成工作台，原报告保持不变。

- 在「视图 → 界面字号」切换 12、14、16 px，默认 14 px。拖动分隔条调整面板，右下角可重新打开隐藏的面板。
- 在右侧选择 0.5、1.5、5.0 mm，依次查看峰值超限、满足约束和无法达到目标功率的情况。在「分析」里对照磁场和电流，或导出 CSV。
- 选择工程树中的原边或副边绕组进入「绕组截面」。上下拖动副边，松开后按最近的已计算间距更新结果。截面和场图方向相同，横向为窗口高度，纵向为窗口宽度。截面尺寸按比例绘制，分块表示匝数，求解时每层按均匀电流密度处理。可切换尺寸和网格，下载 SVG。
- 在「参数扫描」指定基准 A，进入「方案对比」后可独立选择 A 和当前方案 B。差值按 B 减 A 计算，所有场图共用色标。两条电流曲线的光标读数按同一时刻分别线性插值。无目标工作点时保留漏感，相关电流和差值在 CSV 中留空。
- 在命令窗口输入 `help` 查看可用操作。例如 `gap 2` 选择 2 mm 间距，`section` 查看截面，`compare` 比较两组方案，`run` 回放波形。
- 「文件 → 保存」下载示例工程设置，之后可用「打开」恢复基准和当前间距、视图、字号、尺寸标注、网格和分解状态。直接打开 `studio.html#section` 或 `studio.html#compare` 可分别预览截面与 1.5 / 2.0 mm 的对比。

历史 HTML 回放版中的三维模型仅表示部件关系，不按几何尺寸放样。场图取自二维静磁场结果，波形取自 DAB 稳态计算。设计助手按本地规则比较峰值电流。图标来源见 [Lucide 许可](tools/studio/LICENSE-lucide)。

### 浏览器本地求解版

在上述算例目录生成后执行以下命令。第一条仅需在首次构建时联网安装目标工具链。

```sh
rustup target add wasm32-unknown-unknown
python3 tools/studio.py runs/demo --live
```

用 Chrome 打开 `runs/demo/studio-live.html`，选择「磁件设计 → 参数建模」。输入窗口宽高、等效路径长度、边距、两侧匝数与厚度、公共绕组高度、层间距及最大网格步长。截面随输入更新。点击「运行求解」或按 F5 后，Web Worker 调用内嵌的 Rust WebAssembly 模块，重新生成粗细网格、漏感、漏磁场和 DAB 工作点。无需安装本地服务器。运行前右栏与波形显示已有方案的值。

新结果标作 L1、L2 等，可在「方案对比」与原示例或其他自定义方案比较。每个工程可保存 24 个自定义方案，重复求解相同输入会更新同一项。打开工程时依据参数重新求解。离开建模页前请先求解、保存工程或导出当前输入。磁场页可下载包含网格坐标和原边 1 A 下单元磁通密度幅值的 CSV。用「导出算例」下载的 JSON 可按下节命令交给 `wl-cli`。

本版计算理想高磁导边界内的单窗口、两层居中绕组，采用给定长度等效延伸。窗口宽高与等效路径是独立输入。未模拟端部、材料饱和、铁损、温升或绝缘。DAB 采用固定 800 V / 320 V、50 kHz、100 kW 目标和 260 A 峰值约束。文献样机和 324 点扫描是独立数据，不随当前几何更新。

已安装 Python Playwright 和 Chrome 时可运行 `python3 tools/check_live.py runs/demo`，在断网浏览器中生成新算例，再逐项对照本机 Rust CLI 的电流采样与每个网格的磁场数据。两个入口复用相同的求解器，该检查验证接口一致性，物理模型的验证范围见 [验证说明](docs/validation.md)。

如果有独立的早期 DAB 参考 CSV，可再执行 `python3 tools/compare_dab.py /path/to/DAB-sweep-324.csv runs/demo/dab/sweep.csv`。仓库不含这份外部文件。

## 修改设计并重算

复制 [合成设计](fixtures/mft/v1/design.json)，修改带单位的 JSON 字段，再从项目根目录执行以下命令。仅运行求解器不需要 Python。

```sh
cargo run --frozen -p wl-cli -- validate fixtures/mft/v1/design.json
cargo run --release --frozen -p wl-cli -- run fixtures/mft/v1/design.json --out runs/my-design
cargo run --frozen -p wl-cli -- verify runs/my-design
```

- 绕组从左到右排列。每层的 `gap_before_mm` 是相对前一层右边缘的间距，第一层从窗口左边界量起。`bottom_mm` 从底部量起。正匝数表示原边，负匝数表示副边。
- `secondary_offsets_mm` 平移所有副边层。示例以 1.5 mm 为基准，偏移 −1 mm 得到 0.5 mm 间距。`path_mm` 依次为窗口内、侧段和端部的等效路径长度。示例采用单一截面拉伸 300 mm，未建模绕组端部。
- `mesh_mm` 控制细网格最大边长（沿坐标轴）。同时运行两倍步长的粗网格。求解器针对小型截面设有带宽和内存限制。过细的网格会显式报错。
- `dab` 可省略。若给出，总串联电感等于折算到原边的计算漏感加上 `external_uh`。独立的 [324 点矩阵](fixtures/dab/v1/case.json) 直接扫描总串联电感。
- 输出目录含原始输入、结果和带 SHA-256 的 `manifest.json`。计算中断后缺少清单的目录应视为未完成。`verify` 检查文件一致性，不证明来源或物理精度。

| 输出 | 用途 |
| --- | --- |
| `designs.csv` | 每个几何候选的漏感、移相角、峰值和有效值 |
| `sections.csv` | 每段的长度、网格变化、能量一致性与节点数 |
| `field.csv` | 每个网格矩形的两个三角形磁通密度矢量，单位 T，原边 1 A 安匝平衡激励 |
| `waveforms.csv` | 有解点的周期波形，时间单位 s，电流单位 A，保留开关沿 |
| `sweep.csv` | 独立 DAB 参数扫描，包含超限与未夹根记录 |

`PASS` 仅表示该仿真工作点未超过设定的峰值。`PEAK_LIMIT` 仍有有效波形。`NO_PHASE_BRACKET` 保存搜索端点功率，目标点指标留空。`FIELD_ONLY` 表示只求了磁场。尚未评估零电压开通、铁损、温升、绝缘或硬件适用性。

## 开发与验证

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-features --all-targets --locked -- -D warnings
cargo test --workspace --all-features --locked
```

[验证记录和来源](docs/validation.md) 说明解析对照、文献样机偏差与未解决的问题。

计算工作区按职责拆分为 `wl-types`（诊断）、`wl-physics`（SI 模型）、`wl-solver`（场与电路求解）、`wl-analysis`（网格对照与判定）、`wl-project`（输入和清单）、`wl-cli`（运行和导出）。另有 `wl-materials`（材料筛选）、`wl-studio`（应用计算接口）和 `wl-desktop`（跨平台界面）。

[数据层](docs/datasets.md)由 `wl-data`（Arrow 表和 Parquet 文件）、`wl-storage`（本地目录和 SQLite 索引）、`wl-provenance`（运行清单和校验）、`wl-dataset`（归档与复算流程）组成。

后续计划补充端部几何、材料回线校准和独立样机验证。自动迭代目前仅搜索绕组间距。利兹线交流损耗、多变量自动设计、三维求解与多单元 SST 尚未实现。私有数据请留在仓库外或 `private/`。公开代码和数据集的许可与分发范围待确定。
