# WattLattice

**English** · [简体中文](README.zh-CN.md)

WattLattice is a Rust desktop workbench for power electronics research, with a focus on high-power medium-frequency transformers and solid-state transformer (SST) systems. Simulate switching transients from a schematic, or start with winding geometry. The built-in 2D finite element solver computes leakage inductance, the dual active bridge (DAB) model supplies current harmonics, and the AC field solver estimates copper loss turn by turn. In AC Loss you can use the winding impedance at each harmonic to recompute the DAB phase shift and current for a specified output power.

![Project overview with circuit and magnetic design workspaces](docs/images/overview-en.png)

[Desktop guide (中文)](desktop/README.md) · [Models and validation (中文)](docs/validation.md) · [Turn-off example](fixtures/circuit/bridge-turnoff.wlproj) · [Cross-platform builds](.github/workflows/desktop.yml)

## Download a desktop build

Open [Desktop builds](https://github.com/chongliujia/WattLattice/actions/workflows/desktop.yml), sign in to GitHub and select a successful run. Under **Artifacts**, choose the app for your system. Extract the outer Actions ZIP, then unpack the archive inside. Each build includes a SHA-256 checksum, a quick start and example projects. `WattLattice-Validation` contains Linux test results and screenshots.

| System | Archive | Launch |
| --- | --- | --- |
| Windows x64 | `WattLattice-Windows-x64.zip` | Double-click `wattlattice.exe`. |
| Linux x64 | `WattLattice-Linux-x64.tar.gz` | In the extracted directory run `./wattlattice` under X11 or Wayland with OpenGL. |
| macOS | `WattLattice-macOS-*.zip` | Open `WattLattice.app`. The build is ad hoc signed and has not been notarized. |

## Start the desktop app from source

Windows, Linux and macOS share the same [eframe and egui interface](desktop/src/main.rs). Install rustup and run the following command from the repository root. The first build downloads the pinned Rust 1.89.0 toolchain and dependencies. The desktop app runs locally without a browser or Python.

```sh
cargo run --locked -p wl-desktop
```

The development profile keeps the desktop UI unoptimized and optimizes the numerical code. To go straight to the foil example, append `-- fixtures/ac/dab-foil.wlproj`.

- **Language** defaults to English. Click **中文** in the top bar for Simplified Chinese or **EN** to switch back. The app remembers this preference locally and leaves project files unchanged.
- **New project** opens with Ctrl+N or Cmd+N. Choose a name, directory and initial circuit, then click **Create** to save a `.wlproj` file. Start blank or choose DAB, buck, boost, full bridge, LLC, series RLC or 50 kW SST.
- **Try a transformer study** from **Overview → DAB gap example**. This opens a separate copy and runs the [15 kW comparison](#can-one-foil-run-at-higher-loss-while-total-loss-falls) automatically.
- **Run** a simulation in **Circuits** by selecting a component, editing its values and pressing F5. In **Scope**, Space pauses or resumes playback. **Full** reveals the complete record and **Loop** repeats the same samples.
- **Navigation** uses Ctrl or Cmd with 1, 2, 3 or 4 for **Overview**, **Circuits**, **Magnetics** and **SST**. Projects reopen in the saved workspace. A project saved from **Tasks** reopens in **Overview** because task history only lasts for the session. The initial font size is 13 px. Adjust it in **Magnetics → View**. New projects inherit the current size.

## Simulate a 50 kW SST module

Choose **New project → Quick start → Initial circuit → 50 kW SST · 12 switches** or open the [switched example](fixtures/sst/v1/50kw-switched.wlproj). Click Q1–Q12, T1, a bus capacitor or the load to edit its parameters. Press **F5**. The single-phase rectifier, 2 kV link, isolated DAB and 1.5 kV output run together. The resistive load steps from 25 to 50 kW at rated voltage after 60 ms.

![Editable SST power stage with Q5 selected and complementary gate pulses](docs/images/sst-editor-en.png)

In **Gate timing → Go to peak**, inspect the [twelve gates, diode intervals and bridge voltages](docs/images/sst-gates-en.png). Select **T1 field** for the [local foil current distribution and losses](docs/images/sst-field-en.png). The FEM uses the selected cycle and leaves circuit impedance unchanged. **SiC devices** shows each device's conduction loss, current and blocking stress. CSV exports include the active observation interval.

The [cycle-average example](fixtures/sst/v1/50kw.wlproj) gives 48.97 A peak primary current at 320 µF. With the same capacitance, the switched example gives 52.66 A. This changes the outcome of the project's illustrative 50 A screen. See [assumptions and checks](docs/sst.md) and the separate [published test conditions](fixtures/sst/v1/50kw-bench.wlproj).

## Start a DAB design

Choose **New project → DAB design**. Start from **100 kW · P–S** or **15 kW · P–S–P**. Enter the bus voltages, target power, switching frequency, turn counts, primary peak limit and external series inductance. You can switch between the presets without losing your edits in this dialog.

![DAB design with the current winding, circuit preview and a suggested secondary turn count](docs/images/wizard-en.png)

The preview uses the same leakage FEM and single phase shift model as **Circuits**. At 100 kW the original 20:10 design gives 172.78 A primary RMS. With 20:8 the model gives 140.32 A. **Apply turn count** updates the preview. Restore the original count to compare. **Create** saves the displayed values and opens **Overview**. **Open schematic** runs the circuit.

A missed target or exceeded peak limit changes the action to **Save draft**. A separate warning marks points outside the N87 loss fit. The turn search checks a few integer choices at fixed power. Check AC copper loss, temperature and magnetic limits separately.

### Change the operating point

Choose **Overview → Edit targets** in a DAB project. Compare the proposed inputs with the current values. **Circuits** includes external inductance and resistance referred to the primary. **Magnetics** uses the transformer leakage alone. In manual phase mode, only the circuit follows the phase angle. The dialog also shows which inputs drive **AC Loss**.

![Editing a DAB project from 12 to 10 kW with separate circuit and transformer current predictions](docs/images/targets-en.png)

In this 10 kW simulation, adding 5 µH to the 0.806 µH leakage changes the predicted primary peak from 521.48 A to 95.15 A. Both columns use the same 260 A limit. **Apply targets** keeps the schematic, winding and comparison baseline. Open a workspace marked **Recalculate** to refresh its results. One undo restores all edited inputs. Save to update the project file.

## Try a full-bridge inverter

In a new project, choose **Circuits → Templates → Full bridge**. The 400 V, 20 kHz example drives a 120 µH inductor in series with an 8 Ω resistor. Press F5, then click **Live**. Traces fill the first screen from left to right and scroll across a fixed grid. Gate commands on the schematic follow the scope time.

<details>
<summary>Watch the live scope with synthetic measurement noise</summary>

![Gate commands and three scope traces updating during a full-bridge simulation](docs/images/full-bridge-scope-en.gif)

</details>

### Compare switching cycles

1. Open the [jittered full-bridge project](fixtures/circuit/bridge-jitter.wlproj) or set **Max jitter** to **1000 ns** and **Jitter seed** to **42**. Leave synthetic noise off. Press F5 and return to **Live**.
2. Open **Trigger**, choose **I** for the L1 current and set the level to **0 A**. Select **Rising** to align positive-going crossings or **Falling** for negative-going crossings. Voltage channels **V1** and **V2** use levels in volts.
3. Enable **Display persistence** and click **Done**. Wait for **Triggered**, then press Space to pause. The scope places the crossing at time zero with **20% pretrigger** (60 µs in a 300 µs window). Up to six older captures fade behind the current trace.
4. **Window CSV** pauses acquisition and saves only the latest capture, preserving absolute simulation times. To return to a scrolling trace, choose **Trigger → Free run → Done**. Click **Resume** if paused. Trigger and persistence settings last for the current acquisition. The project stores PWM jitter settings.

![L1 current triggered at 0 A on a rising edge, with six earlier traces and PWM settings](docs/images/trigger-en.png)

Jitter changes PWM event times in the transient solver. The maximum period deviation J ranges from zero (off) to 10% of the nominal period T. All switches share one clock. Its first boundary is fixed and later boundaries have seeded offsets within ±J/2. Each period lies within T ± J. Adjacent errors are correlated and phase drift stays bounded. The example allows 49–51 µs periods and preserves the 500 ns dead time. Last-cycle statistics use a nominal period. [Timing model and checks (中文)](docs/validation.md#19-pwm-周期抖动与边沿触发)

| Question | What to inspect |
| --- | --- |
| How does startup evolve? | **Live** carries inductor currents, capacitor voltages and PWM phase across solver blocks. Select the simulated time span per screen. At 1×, one screen takes about five seconds to display. |
| What comes from measurement noise? | In **Noise setup**, apply a seeded measurement model. Compare **Raw**, **Noisy** and **Noise**. The synthetic noise floor and voltage ringing leave the circuit solution unchanged. |
| What causes the turn-off overshoot? | Open the [turn-off project](fixtures/circuit/bridge-turnoff.wlproj). In **Scope**, click **Expand**, then **Next edge** twice. Inspect Q1 voltage near 25 µs. The circuit includes fixed switch output capacitance and series bus inductance and resistance. Synthetic noise is off. |
| Which frequencies dominate? | **FFT** analyzes the complete single-run record of the selected channel. **EMI scan** covers the part of 150 kHz–30 MHz within the available sample bandwidth. This is a spectral screen only. It cannot establish compliance. |

To open the turn-off project directly, run

```sh
cargo run --locked --release -p wl-desktop -- fixtures/circuit/bridge-turnoff.wlproj
```

## From winding geometry to circuit performance

![Magnetic design workspace with winding geometry and solver controls](docs/images/magnetics-en.png)

<details>
<summary>Inspect the nonlinear FEM solution for the N87 core</summary>

Select **Core** in **Magnetics** to inspect flux lines, flux density and the Newton residual. This example uses the built-in project and a prescribed flux boundary.

![2D N87 core field with flux lines, color scale and material parameters](docs/images/core-en.png)

</details>

| Workspace | Experiments |
| --- | --- |
| **Magnetics** | Arrange 2–8 winding layers. Adjust interleaving, turns, thickness and spacing. Inspect the 3D assembly, cross sections, meshes, leakage field and nonlinear N87 magnetostatic solution. Export a grouped OBJ. |
| **Circuits** | Use modified nodal analysis (MNA) for discrete switches, complementary PWM, dead time, parasitics and three probes. Dedicated models cover single-phase-shift DAB steady state and series RLC step response. |
| **DAB sweep** | Combine input and output voltages, switching frequency and either power target or phase shift for up to 4,096 operating points. Check peak margin and screen both bridges for zero-voltage switching (ZVS). Apply a selected point to the circuit. [Sweep validation](docs/validation.md#15-dab-多工况扫描) |
| **AC Loss** | With foil on both sides, solve the 2D AC field for a sinusoid or DAB harmonics. Inspect current density and loss per turn. In target-power mode the circuit and AC calculation share external series L and R. |
| **Design search and validation** | A local Gaussian process proposes winding spacings for FEM and DAB evaluation. **Tasks** records meshes and Newton iterations. Compare two published geometries and an independent 324-point DAB sweep. |

### Does the DAB current exceed its limit?

Open the [100 kW foil project](fixtures/ac/dab-foil.wlproj) from a current source build. In an existing foil design choose **AC Loss → Impedance feedback** and press **F5**. The option defaults to off. The v0.1.0-alpha binaries predate this feature.

![DAB current, winding impedance and peak at different harmonic cutoffs](docs/images/coupled-en.png)

At a **260 A** limit, the first three odd harmonics (1, 3, 5) give **261.42 A** peak. Select **7** under **Max order** and solve again. The peak falls to **258.20 A**, while the estimated straight-section copper loss rises from **20.31 to 21.42 kW**. Each row solves for the same output power. The limit check depends on which harmonics are included. Use the peak for screening only.

The dashed line shows the fixed-parameter time-domain solution. Differences include harmonic truncation. Select a harmonic in the table and switch to **Loss density** to locate the loss in the winding. The **Power sweep** button compares both models over the same voltage, frequency and power grid. Circuits and ZVS checks retain the fixed-parameter model.

### Scan a DAB transformer across loads

Choose **Power sweep** from the example above, or select **Include AC foil loss** in a target-power **DAB sweep** and press **F5**. Select the voltage pair and switching frequency, then click a curve or table row. **Apply to AC Loss** opens that point for field inspection. Ctrl+Z or Cmd+Z restores the previous settings.

![Peak and copper loss across the 100 kW transformer load range](docs/images/foil-sweep-en.png)

At the default cutoff of 5, the foil model reaches 222 of 270 requested operating points. Of those, 86 exceed the 260 A limit. Diamonds mark the 25 points where changing the harmonic cutoff changes the limit check. **Sweep results CSV** keeps the fixed-parameter and foil results in separate columns. [How the comparison is checked](docs/validation.md#21-dab-铜损工况扫描) (中文).

### How does winding temperature change the DAB operating point?

Open the [100 kW thermal project](fixtures/ac/dab-thermal.wlproj) in a development build, or choose **AC Loss → Thermal feedback** and press **F5**. At each trial temperature, the solver updates copper conductivity, recalculates each harmonic field and finds the phase shift for the same output power. **Heat balance** shows the steady heat flows. Hover over the chart or table to inspect a solver iteration.

![Heat paths, convergence and copper loss at ambient and steady state](docs/images/thermal-en.png)

With the example thermal resistances and a 25 °C ambient, the P-S winding settles at **93.83 °C** and the core at **77.73 °C** after five iterations. The uniform-current loss rises from 269 to 339 W. Additional AC loss falls enough to bring total straight-section copper loss from 20.15 to 18.01 kW. The estimated peak still exceeds 260 A at the fifth harmonic cutoff.

The [six-case study](tools/thermal_study.py) compares P-S and P-S-P windings with two harmonic cutoffs and an optional ideal series inductor. It writes editable projects, solver inputs and CSV files. Run in a new directory.

```sh
cargo build --locked -p wl-studio --bin wl-engine
python3 -B tools/thermal_study.py runs/thermal-study
```

The model estimates **steady mean temperatures** with illustrative thermal resistances and fixed near-room N87 loss. It excludes end turns and external component heating. Hot spots and warm-up time require further modelling and measurements. [Equations, limits and comparison](docs/validation.md#22-双节点电热迭代) (中文).

### Where is the hottest turn?

Open the [100 kW interleaved transformer](fixtures/ac/dab-heat.wlproj), or enable **AC Loss → 2D heat transfer** and press **F5**. Hover over the map or a turn to compare temperature with local copper loss. Use **Mesh** to inspect the graded cells and **Turn temperatures CSV** to save per-turn results. The field also works with a fixed copper temperature or sinusoidal excitation.

![Steady window temperature, foil hot spot and linked per-turn temperature and loss charts](docs/images/heat-en.png)

This P-S-P example includes 5 µH of external series inductance and harmonics through order 7. The solver maps 4,567 W to 51,352 heat elements. The hottest copper node is on **S9**. Its estimated **198.45 °C exceeds the 180 °C range of the copper conductivity model**. Treat it as a warning. The two-node network sets the AC temperature at 42.46 °C. The 2D field uses separate cooling conditions along the four edges. Its local temperatures do not feed back into the electrical solve.

After building `wl-engine`, run `python3 -B tools/check_heat.py --coarse` to check both meshes. Run `python3 -B tools/thermal_study.py runs/heat-study --heat` to export six fields and 180 turn records with range flags. [Model and verification](docs/validation.md#23-二维稳态导热有限元) (中文).

### How does local temperature change the copper loss?

Open the [100 kW turn feedback project](fixtures/ac/turn-feedback.wlproj) or enable **AC Loss → 2D heat transfer → Turn feedback** and press **F5**. Each completed iteration updates the plot. After the solve, select **Convergence** and click a step to compare it with the first pass. Hover over a turn to see its winding ID, global index and loss. **Turn feedback CSV** exports the history. **Turn temperatures CSV** on the temperature tab exports the final state.

![Two convergence criteria, per-turn temperatures and a breakdown of copper loss](docs/images/turn-convergence-en.png)

The new example uses an illustrative insulation conductivity of **4 W/(m·K)**. The example above uses 2 W/(m·K). Within this new case, updating all 30 conductivities and the DAB phase at a fixed 100 kW output takes five iterations. The hot spot on **S9** moves from **126.63 to 118.40 °C**. Uniform-current loss increases by 77 W while additional AC loss falls by 473 W. The net decrease of **396 W** is specific to this geometry and operating point.

The model assigns one conductivity to each foil using its mean temperature. It omits core heating and end turns. Run `python3 -B tools/check_turn_feedback.py` after building `wl-engine` to verify the [input](fixtures/ac/turn-feedback.json) and both endpoints. [Method, mesh comparison and data formats](docs/validation.md#24-逐匝电磁热双向耦合) (中文).

### How fast does the winding heat up after a load step?

Open the [50 to 100 kW transient project](fixtures/ac/transient.wlproj). In **AC Loss**, enable **2D heat transfer → Turn feedback → Transient heat** and press **F5**. **Thermal trace** plots the results as each time step converges. Click a row, open **Temperature** and choose **Play maps** to replay the computed fields on one temperature scale.

![Load step, winding temperatures, boundary cooling and stored heat over 120 seconds](docs/images/transient-en.png)

The winding starts at 25 °C. The hot spot reaches **42.70 °C at 30 s** under 50 kW. After the step to 100 kW it reaches **106.47 °C at 120 s**. The window is still storing 148 W at that point. This quick example retains the first and third harmonics. With the finer mesh, including harmonics through order 7 raises the final estimate by 9.77 K compared with order 3 on that same mesh. The cooling and heat capacities are illustrative.

**Time CSV** exports 12 intervals and **Turns CSV** exports 360 turn records. To generate a separate [four-profile comparison](tools/check_transient.py) after building `wl-engine`, run `python3 -B tools/check_transient.py --compare runs/time-profiles`. [Time integration and validation](docs/validation.md#25-瞬态电磁热仿真) (中文).

### How much heat reaches the ferrite?

Open the [25 to 50 kW project](fixtures/ac/assembly.wlproj) in **AC Loss**. **Core & insulation** extends the thermal mesh beyond the winding window. In **Materials**, click the section to pin the probe and inspect thin gaps in the enlarged strip. **Materials CSV** includes the five volumes and their thermal properties.

![Ferrite frame, window fill, foil and separate turn and layer insulation with a magnified section](docs/images/materials-en.png)

At **120 s** the hottest foil reaches **67.12 °C** and the core reaches **50.63 °C**. The window transfers **957 W** into the core, while the core generates **6.03 W** internally. These powers have different meanings. Turn off **Transient heat** and press **F5** to compare the 50 kW steady solution at **79.31 °C** and **59.89 °C**.

<details>
<summary>Inspect the two hot spots and the energy balance</summary>

![Thermal trace with two hot spots, total heat, cooling and storage](docs/images/assembly-en.png)

</details>

This screening model distributes fixed N87 loss uniformly over a frame with the same ferrite volume. It assumes perfect contact and illustrative cooling. The quick example retains harmonics 1 and 3. Adding orders 5 and 7 raises the final copper estimate by **4.73 K** on the same mesh. After building `wl-engine`, run `python3 -B tools/check_assembly.py --compare runs/assembly-study --refine --bundle` to create `WattLattice-assembly.zip` with the fields, projects and comparison tables. [Model, assumptions and verification](docs/validation.md#26-磁芯与多材料导热) (中文).

### Where does the core generate heat?

Open the [local N87 loss project](fixtures/ac/local-loss.wlproj). **Core loss** shows the magnetic triangles above the equivalent thermal frame. Switch between **Specific loss** and **Flux density**. On the lower map the circle marks the cell with the strongest heat source and the diamond marks the hottest core node. Pick a time in **Thermal trace** and return to **Core loss** to compare their temperatures.

![Local N87 loss on the magnetic triangles and projected heat generation with separate source and temperature markers](docs/images/local-loss-en.png)

At 120 s the peak source cell centre is **38.17 °C**, while the hottest core node is **55.17 °C**. Heat from the winding also enters the core. The integrated iron loss is **6.1130 W** versus **6.3551 W** for uniform flux on this same design. The earlier project uses a different cross section and mass. This model requires an ungapped rounded rectangle and 15–60 mT in every ferrite triangle.

**Core loss CSV** exports one row per magnetic element. Run `python3 -B tools/check_local_loss.py --compare runs/local-study --bundle` after building `wl-engine` for the [uniform and refined mesh comparison](tools/check_local_loss.py). [Assumptions, mapping and checks](docs/validation.md#27-局部铁损与热源映射) (中文).

### Can one foil run at higher loss while total loss falls?

Choose **Overview → DAB gap example** or open the [15 kW project](fixtures/ac/loaded-gap.wlproj). Both cores deliver the same power. The solver adjusts the phase shift separately for each core. With a 1 mm gap, the simulated straight-section copper loss falls from **144.01 to 140.36 W**. The nearest primary turn, **P12**, rises from **0.95 to 1.70 W**.

![Loaded comparison with a lower total and the largest rise marked at P12](docs/images/loaded-gap-en.png)

- Click a bar to pin a turn. Switch **Gapped / Ungapped** or **H1 / H3** to inspect its field. Click the bar again to release it. The bars sum all solved orders.
- Edit the target power or gap, review the changes and press **F5**. **Undo edit** steps back through the edits. **Turn loss CSV** exports the per-turn totals and **Harmonics CSV** exports the operating points by frequency.
- The example uses a linear 2D model at fixed temperature with harmonics 1 and 3. It excludes core loss, saturation and end turns. After building `wl-engine`, run `python3 -B tools/check_loaded_gap.py --bundle` to check both ports and create `WattLattice-loaded-gap.zip` with the fields, CSVs and checksums. [Model and validation](docs/validation.md#29-等功率带载气隙对照) (中文).

### Which foil is most sensitive to a core gap?

Open the [gap comparison](fixtures/ac/fringing.wlproj) in **AC Loss → Gap fringing**. Switch between **Gapped** and **Ungapped** on the same colour scale. Hover over a bar to locate its foil. **Gap turns CSV** saves the signed change in eddy loss for each turn.

![Gap detail at 50 kHz and the eddy loss difference for each of 18 foil turns](docs/images/fringing-en.png)

With the secondary open at **53.07 mT RMS**, a **1 mm** cut in the right leg increases simulated eddy loss by **2.219 W** over the 150 mm straight section. The nearest foil, P12, accounts for **56.7%**. This comparison includes the change in magnetizing current. Keep it separate from the loaded DAB loss.

The model uses a linear square-corner frame and a finite air box. After building `wl-engine`, run `python3 -B tools/check_fringing.py --sensitivity --bundle` to verify the fields and generate `WattLattice-fringing.zip` with 90 turn records across five gap lengths. [Assumptions, mesh checks and export format](docs/validation.md#28-气隙边缘场与空载涡流损耗) (中文).

## Archive a DAB sweep

In a DAB project, open **DAB sweep**, wait for the calculation to finish and choose **Datasets → Archive run**. The default folder sits next to the project. For example, `DAB study.wlproj` uses `DAB study.wldata`. Each run keeps all operating points, including filtered rows, current limit violations and targets without a phase solution.

![A 12 kW DAB sweep with all 270 operating points recomputed from the archive](docs/images/dataset-en.png)

Select a run and choose **Verify files** to check its contents or **Recompute** to compare it with the current solver. Both actions leave the open design unchanged. The data stays local and is marked as simulation. The [dataset guide](docs/datasets.md) covers the Parquet schema, CLI, Python checks and index recovery.

```sh
cargo run --locked -p wl-cli -- dataset create fixtures/dab/v1/operating.json --out runs/example.wldata
cargo run --locked -p wl-cli -- dataset list runs/example.wldata
```

The 100 kW example has 143 points within the primary peak limit, 94 over the limit and 33 without a bracketed phase solution.

## Generate scope datasets

Use a graphical desktop session and Python 3.10 or later. The walkthrough drives the native UI to create, save and reopen example projects, then exports the results. Use a fresh output directory for each run.

```sh
cargo build --locked --release -p wl-studio --bin wl-engine
cargo run --locked --release -p wl-desktop --features walkthrough -- --walkthrough runs/user-test
python3 -B tools/check_acquisition.py runs/user-test --extended --bundle
python3 -B tools/check_trigger.py runs/user-test --bundle
```

The scripts save two archives under `runs/user-test/`. Both include editable projects and standalone checks. Desktop time traces use µs, A and V. Two rows at the same PWM edge give its left and right limits.

`WattLattice-acquisition.zip` covers two full-bridge projects.

| File | Contents |
| --- | --- |
| `inverter-raw.csv` | Single-run trace with both sides of switching events |
| `scope-measurement.csv` | Paired clean and synthetic samples, noise settings and seed |
| `scope-stream.csv` | Frozen live window with absolute times |
| `scope-spectrum.csv` | Positive-frequency RMS lines for noisy L1 voltage, frequency spacing and window settings |
| `turnoff.csv` | L1 current, Q1 voltage and bus terminal voltage with parasitics enabled and synthetic noise off |

`WattLattice-trigger.zip` adds a jittered run (`jitter-raw.csv`) and two L1 zero-crossing captures (`trigger-rise.csv` and `trigger-fall.csv`). The checker reconstructs gate timing from the seed and verifies dead time, circuit equations and trigger positions.

For machine learning, split by independent operating condition. Keep neighboring samples and all noise variants of one record in the same split. These examples are simulations and synthetic measurements without hardware calibration. Check provenance and permissions before release. See [acquisition and spectrum validation](docs/validation.md#18-连续采集寄生参数与频谱).

## Reproduce the desktop checks

With a graphical session, run the following commands for default cases, screenshots and data archives. To recompute a custom schematic, export **Circuits → Export → Circuit input JSON** and substitute that file in the `wl-engine` command. The check scripts expect the built-in examples.

```sh
cargo run --locked --release -p wl-desktop -- --smoke runs/screens
python3 tools/check_desktop.py runs/screens --bundle
cargo run --locked --release -p wl-studio --bin wl-engine < runs/screens/circuit-dab-input.json > runs/screens/dab-recomputed.json
python3 tools/check_circuit.py runs/screens --bundle
python3 tools/check_switched.py runs/screens --bundle
```

- `WattLattice-core-data.zip` includes the project, field solutions, OBJ, CSV and checksums.
- `WattLattice-circuit-data.zip` includes editable DAB and RLC projects, input and result JSON, waveforms, checks and checksums.
- `WattLattice-switched-data.zip` covers buck, boost, full bridge and LLC startup from zero initial conditions.

See [schematic validation](docs/validation.md#11-电路原理图与波形验证) and [switching transients](docs/validation.md#12-开关瞬态与工程总览) for model assumptions.

## Recompute the AC field

In a shell with input and output redirection, run the [foil and DAB example](fixtures/ac/foil.json). Results include harmonic currents, primary-referred impedance, per-turn losses and element fields. For sinusoidal excitation set `settings.dab` to `false` and specify the primary RMS current in `sine_rms_a`. Frequency still comes from `window.dab.frequency_hz`.

```sh
cargo run --locked --release -p wl-studio --bin wl-engine < fixtures/ac/foil.json > ac-results.json
cargo test --release --locked -p wl-solver --test foil -- --nocapture
```

Once `runs/screens` exists, `python3 tools/foil_study.py runs/screens` compares three layer sequences at five frequencies in `runs/screens/foil-study`. Run `python3 tools/dab_study.py runs/screens` for six 100 kW DAB cases in `runs/screens/dab-study`, including interleaved windings with matched total series inductance. See [AC field validation](docs/validation.md#10-铜箔窗口的二维交流场).

### Reproduce the impedance feedback study

Set `settings.coupled` to `true` with `settings.dab` enabled in a `wl.ac-foil.v1` input. The following commands generate six simulated operating points, independently check the fields and power balance, and test an unreachable 1 MW target. No graphical session is required.

```sh
cargo build --locked --release -p wl-studio --bin wl-engine
python3 -B tools/check_coupled.py runs/coupled-study --bundle
```

`runs/coupled-study/WattLattice-coupled.zip` includes the inputs, CSV tables by operating point, harmonic and turn, a manifest and the verification script. [Model and validation](docs/validation.md#20-dab-频变阻抗耦合) (中文).

## Generate an offline report

After the initial dependency download, the report scripts use Python's standard library. Use a new directory for each run.

```sh
cargo fetch --locked
python3 tools/reproduce.py runs/demo
```

Open `runs/demo/report.html` in a browser. The self-contained report compares field maps, currents and peak margins for four precomputed cases, two published geometries and a 324-point DAB sweep.

### Legacy HTML playback

The Chinese-language `studio.html` in the same folder replays saved results. Regenerate it with `python3 tools/studio.py runs/demo`. Try 0.5, 1.5 and 5.0 mm winding spacings to see the peak limit exceeded, the constraint satisfied and the target power out of range. Use `help` for commands such as `gap 2`, `section`, `compare` and `run`. Direct links `studio.html#section` and `studio.html#compare` open the winding and comparison views.

The section drawing uses geometry to scale. The legacy 3D view illustrates assembly relationships only. Field maps share a color scale, comparison values use B − A and unsolved waveforms remain blank. The design assistant compares results using local rules. See the [Lucide license](tools/studio/LICENSE-lucide).

### Browser solver experiment

After generating the report, install the WebAssembly target once and build the local solver page.

```sh
rustup target add wasm32-unknown-unknown
python3 tools/studio.py runs/demo --live
```

Open `runs/demo/studio-live.html` in Chrome. On the magnetic design page edit geometry and mesh settings, then press F5. A Web Worker runs embedded Rust WebAssembly to update meshes, leakage inductance, field maps and the DAB point. Save up to 24 custom cases, export field CSV or pass exported case JSON to `wl-cli`. Reopening a project recomputes saved inputs.

This browser model uses two centered layers, a single rectangular window and an ideal high-permeability boundary. It omits winding ends, saturation, core loss, thermal and insulation effects. The DAB example uses 800 V / 320 V, 50 kHz, a 100 kW target and a 260 A peak limit. Reference cases and the 324-point sweep are independent of geometry edits.

With Python Playwright and Chrome installed, run `python3 tools/check_live.py runs/demo` to compare offline browser and native CLI outputs from the same solver. This tests interface consistency. If you have an independent reference CSV, use `python3 tools/compare_dab.py /path/to/DAB-sweep-324.csv runs/demo/dab/sweep.csv`. The external reference file is not included.

## Edit a design and solve from the CLI

Copy the [synthetic design](fixtures/mft/v1/design.json), edit the unit-labeled JSON fields and substitute the new path below. The frozen commands require a populated Cargo cache.

```sh
cargo run --frozen -p wl-cli -- validate fixtures/mft/v1/design.json
cargo run --release --frozen -p wl-cli -- run fixtures/mft/v1/design.json --out runs/my-design
cargo run --frozen -p wl-cli -- verify runs/my-design
```

- Layers run left to right. `gap_before_mm` starts at the preceding layer's right edge or the left window wall. `bottom_mm` starts at the bottom. Positive turns denote primary, negative turns secondary.
- `secondary_offsets_mm` moves all secondary layers. A −1 mm offset reduces the example's 1.5 mm gap to 0.5 mm. `path_mm` specifies effective window, side and end lengths. The example extrudes a single section by 300 mm and omits end windings.
- `mesh_mm` limits the axis-aligned fine mesh spacing. The coarse mesh uses twice that spacing. The solver enforces bandwidth and memory limits.
- With the optional `dab` block, total series inductance is primary-referred leakage plus `external_uh`. The [324-point reference](fixtures/dab/v1/case.json) sweeps total series inductance directly.
- An incomplete run may lack `manifest.json`. The `verify` command checks SHA-256 file integrity. Provenance and physical accuracy require separate validation.

| Output | Contents |
| --- | --- |
| `designs.csv` | Leakage inductance, phase shift, peak and RMS current per candidate |
| `sections.csv` | Segment lengths, mesh sensitivity, energy consistency and node counts |
| `field.csv` | Flux density vectors in tesla for both triangles of each grid cell with 1 A primary current and balanced ampere-turns |
| `waveforms.csv` | Periodic waveforms for solved points in seconds and amperes, including switching edges |
| `sweep.csv` | Independent DAB sweep with over-limit and unbracketed targets |

For this CLI sweep, `PASS` only checks the peak current limit. `PEAK_LIMIT` retains usable waveforms. `NO_PHASE_BRACKET` reports endpoint powers with target metrics blank. `FIELD_ONLY` denotes a field solution alone. These statuses do not establish ZVS, core loss, temperature rise, insulation performance or hardware suitability.

## Development and scope

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-features --all-targets --locked -- -D warnings
cargo test --workspace --all-features --locked
```

The workspace separates diagnostics (`wl-types`), SI models (`wl-physics`), field and circuit solvers (`wl-solver`), convergence checks (`wl-analysis`), manifests and inputs (`wl-project`), material screening (`wl-materials`), application services (`wl-studio`), command-line runs (`wl-cli`) and the desktop interface (`wl-desktop`).

The [dataset layer](docs/datasets.md) combines typed Arrow tables and Parquet files (`wl-data`), the local SQLite catalog (`wl-storage`), run manifests (`wl-provenance`) and the shared archive and replay workflow (`wl-dataset`). The [validation notes](docs/validation.md) cover analytical comparisons, published prototypes and open questions.

Current design search varies winding spacing only. Litz-wire AC loss, multivariable optimization, 3D field solutions and multi-cell SST simulation remain open. Further work includes end geometry, material loop calibration and independent hardware validation.

Keep private data outside the repository or under `private/`. Code and dataset licensing and distribution terms remain to be determined.
