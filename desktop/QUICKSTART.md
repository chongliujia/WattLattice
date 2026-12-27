# WattLattice desktop

## Start the workbench

Extract the whole archive and open the application for your operating system. Rust and Python are only needed for development.

| Platform | How to launch |
| --- | --- |
| Windows x64 | Double-click `wattlattice.exe` in the extracted folder. |
| Linux x64 | In the extracted directory run `./wattlattice` from a graphical X11 or Wayland session with OpenGL. |
| macOS | Open `WattLattice.app`. The local build is ad hoc signed and has not been notarized. |

The first launch uses English. Click **中文** in the top bar for Simplified Chinese. Click **EN** to switch back. The next launch uses the saved preference.

## Try a full bridge

1. Open **Templates → Full bridge** on the overview page, or open `examples/bridge-jitter.wlproj` with Ctrl+O or Cmd+O. The examples on macOS are inside `WattLattice.app/Contents/Resources/examples`. Save an editable copy outside the application bundle.
2. Press F5 to simulate, select **Live** and open **Trigger**. Select **Rising**, **I**, **0 A** and **Display persistence**. Select **Done**. Press Space to pause or resume.
3. Select **Window CSV** to save the current acquisition with absolute simulation times. All examples use simulated data without hardware calibration.

The [repository](https://github.com/chongliujia/WattLattice) includes build instructions, solver validation and scripts to check the exported data.

## 中文快速入门

完整解压后，在 Windows 双击 `wattlattice.exe`，Linux 桌面终端运行 `./wattlattice`，macOS 打开 `WattLattice.app`。首次启动默认英文，点击右上角 **中文** 切换，程序会记住语言。

在工程总览选择「全桥逆变器」，或打开示例 `examples/bridge-jitter.wlproj`。按 F5 求解，选择「连续 → 触发 → 上升沿」，选电流 I、0 A 和「保留余辉」，点「完成」。空格暂停或继续。「窗口 CSV」保存本次采集。示例均为未经实测标定的仿真数据。

[中文操作手册](README.zh-CN.md)
