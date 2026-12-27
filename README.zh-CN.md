# WattLattice

[English](README.md) · **简体中文**

面向大功率中频变压器和固态变压器（SST）的 Rust 电力电子研发工作台。可以从原理图求解开关瞬态，也可以从绕组几何出发，用自研二维有限元求解器计算漏感，再用 DAB 稳态电流评估铜箔绕组的逐匝交流损耗。交流场与电路目前为单向耦合。

![工程总览，当前工程的 DAB 原理图与中频变压器三维装配](docs/images/overview-zh.png)

[桌面操作手册](desktop/README.md) · [物理模型与验证](docs/validation.md) · [示例工程](fixtures/circuit/bridge-turnoff.wlproj) · [跨平台构建](.github/workflows/desktop.yml)

## 下载桌面程序

登录 GitHub，在[桌面构建记录](https://github.com/chongliujia/WattLattice/actions/workflows/desktop.yml)选择一次成功的构建。在页面下方 **Artifacts** 中下载对应平台的程序。解压外层 ZIP 后，再解压下面的应用包。包旁附有 SHA-256 校验文件，包内含快速入门和两份全桥示例。`WattLattice-Validation` 单独存放 Linux 测试数据及截图。

| 系统 | 应用包 | 启动方式 |
| --- | --- | --- |
| Windows x64 | `WattLattice-Windows-x64.zip` | 双击 `wattlattice.exe` |
| Linux x64 | `WattLattice-Linux-x64.tar.gz` | 在解压目录运行 `./wattlattice`，需要 X11 或 Wayland 图形环境及 OpenGL |
| macOS | `WattLattice-macOS-*.zip` | 打开 `WattLattice.app`，使用本地临时签名，未经公证 |

## 从源码启动 Rust 桌面工作台

Windows、Linux 和 macOS 共用 [eframe / egui 界面](desktop/src/main.rs)。安装 rustup，在仓库根目录执行下列命令。仓库固定 Rust 1.89.0，首次构建需要下载工具链和依赖。桌面程序在本机运行，Python 仅用于下面的复算、打包和报告脚本。

```sh
cargo run --locked --release -p wl-desktop
```

- **切换语言**　首次启动默认英文。点击右上角 **中文** 切换到简体中文，点击 **EN** 切回英文。下次启动沿用选择，语言偏好独立于工程文件。
- **新建工程**　从「工程总览」按 Ctrl / Cmd + N，选择名称、目录和初始电路。点击「创建工程」生成 `.wlproj`。可以从空白图开始，也可以选择 DAB、Buck、Boost、全桥逆变、LLC 或串联 RLC。
- **运行仿真**　在「电力电子」选中元件修改参数，按 F5。点击「示波器」看单次记录，按空格定格。「全览」立即显示完整记录，「循环」重复同一批样本。
- **切换工作区**　Ctrl / Cmd + 1、2、3 分别进入工程总览、电路和磁件设计。首次默认字号 13 px，可在「磁件设计 → 视图」调整，新工程沿用当前字号。重开时恢复已保存的工作区。在「求解任务」中保存的工程会回到总览，任务历史只保留在当前会话。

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

计算工作区按职责拆分为 `wl-types`（诊断）、`wl-physics`（SI 模型）、`wl-solver`（场与电路求解）、`wl-analysis`（网格对照与判定）、`wl-project`（输入和清单）、`wl-cli`（运行和导出）。另有 wl-materials（材料筛选）、wl-studio（应用计算接口）和 wl-desktop（跨平台界面）。

下一轮将推进频变阻抗与 DAB 的耦合、端部几何和材料回线校准，并补充独立样机验证。自动迭代目前仅搜索绕组间距。利兹线交流损耗、多变量自动设计、三维求解与多单元 SST 尚未实现。私有数据请留在仓库外或 `private/`。公开代码和数据集的许可与分发范围待确定。
