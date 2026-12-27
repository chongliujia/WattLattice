"""Run a new Studio design in offline Chromium and compare it to a native CLI run."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess
import tempfile

from playwright.sync_api import sync_playwright

PARAMETERS = dict(width=25.5, height=104, length=310, coil=97, np=21, ns=11,
                  tp=5.5, ts=6.25, gap=1.7, edge=2.2, mesh=.6)


def rows(path):
    with path.open(encoding="utf-8", newline="") as file:
        return list(csv.DictReader(file))


def check_numeric(actual, expected):
    assert math.isclose(float(actual), float(expected), rel_tol=1e-10, abs_tol=1e-9), (actual, expected)


def check_native(cli, work, result):
    native = work / "native"
    subprocess.run([cli, "run", work / "input.json", "--out", native], check=True)
    subprocess.run([cli, "verify", native], check=True)
    row, = rows(native / "designs.csv")
    assert result["status"] == row["status"] == "PEAK_LIMIT"
    for key in ("leakage_uh", "coarse_uh", "ratio", "series_uh", "phase_deg", "peak_a", "rms_a", "pout_w"):
        check_numeric(result[key], row[key])
    traces = rows(native / "waveforms.csv")
    for (t, i), point in zip(result["trace"], traces, strict=True):
        check_numeric(t, float(point["time_s"]) * 1e6)
        check_numeric(i, point["primary_a"])
    field = rows(native / "field.csv")
    for cell, source in zip(rows(work / "browser.csv"), field, strict=True):
        for axis in ("x0", "x1", "y0", "y1"):
            check_numeric(cell[axis + "_mm"], float(source[axis + "_m"]) * 1e3)
        norm = sum(float(source[k]) ** 2 for k in ("bx_se_t", "by_se_t", "bx_nw_t", "by_nw_t"))
        check_numeric(cell["cell_rms_B_uT_at_1A"], math.sqrt(norm / 2) * 1e6)
    print(f"PASS · {len(field)} field cells and {len(traces)} current samples")


def check_browser(page, work):
    def edit(key, value):
        page.fill(f"[data-param={key}]", str(value))

    def save(selector, name):
        with page.expect_download() as download:
            page.click(selector)
        download.value.save_as(work / name)

    run = ".builder [data-act=run]"
    edit("width", 10)
    assert page.is_disabled(run)
    edit("width", 22)
    edit("np", 3.5)
    assert page.is_disabled(run)
    for key, value in PARAMETERS.items():
        edit(key, value)
    save(".builder [data-act=inputJson]", "input.json")
    study = json.loads((work / "input.json").read_text())
    assert study["layers"][1]["turns"] == -11
    assert study["layers"][1]["gap_before_mm"] == 1.7
    page.click(run)
    page.wait_for_selector(".liveField")
    result = page.evaluate("current()")
    assert "超限" in page.inner_text("#inspector")
    save(".liveField [data-act=fieldCsv]", "browser.csv")
    save("#quick [data-act=save]", "project.wlproj")
    page.reload()
    page.set_input_files("#file", work / "project.wlproj")
    page.wait_for_selector(".liveField")
    check_numeric(page.evaluate("current().leakage_uh"), result["leakage_uh"])
    page.click(".liveField [data-act=design]")
    edit("gap", 8)
    page.press("[data-param=gap]", "F5")
    page.wait_for_selector(".liveField")
    assert "不可达" in page.inner_text("#inspector")
    assert page.locator(".graph").count() == 0
    page.click(".liveField [data-act=design]")
    edit("mesh", .1)
    page.click(run)
    page.wait_for_selector("#solveError")
    assert "网格" in page.inner_text("#solveError")
    assert page.evaluate("current().gap") == 8
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--cli", type=Path, default=Path("target/release/wl-cli"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        with sync_playwright() as pw:
            browser = pw.chromium.launch(headless=True, channel="chrome")
            page = browser.new_page(viewport={"width": 1440, "height": 940}, offline=True)
            page.set_default_timeout(6000)
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.goto((args.root / "studio-live.html").resolve().as_uri() + "#design")
            result = check_browser(page, work)
            assert not errors, errors
            browser.close()
        check_native(args.cli.resolve(), work, result)


if __name__ == "__main__":
    main()
